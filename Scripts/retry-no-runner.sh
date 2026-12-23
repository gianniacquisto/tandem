#!/bin/sh
# Re-run the jobs GitHub never gave a runner (TAN-1007). It looks at the failed
# pull request and push runs of `ci.yml` and `release.yml` from the last 24
# hours; `release.yml` runs on a pull request only on a release line whose copy
# predates TAN-987. A run with a real failure never has that failure re-run.
#
# Usage: GITHUB_REPOSITORY=owner/name sh Scripts/retry-no-runner.sh
# A dry run unless DRY_RUN=false. Needs `gh` (signed in) and `jq`. Exits 1 when
# an API call failed, after the other runs were handled.
#
# Head branch names come from forks. They are read from JSON into quoted
# variables, URL-encoded for queries and never printed.
set -eu

repo=${GITHUB_REPOSITORY:?}
dry_run=${DRY_RUN:-true}
max_attempts=5
not_acquired="was not acquired by Runner of type hosted"
knock_on_step="Verify: the builds are green"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failed=0
said=0
# The workflows with a re-run on `main` in this sweep: they share one group.
main_taken=

say() {
  said=1
  echo "$1"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "- $1" >> "$GITHUB_STEP_SUMMARY"
  fi
}

# `gh`'s own error text can carry a URL with a branch name in it.
api() {
  gh api "$@" 2> /dev/null
}

encode() {
  jq -rn --arg v "$1" '$v | @uri'
}

# Sorts the latest attempt's unsuccessful jobs of run $1. Sets `no_runner` to
# the ids of the jobs without a runner and `real` when something else failed.
sort_jobs() {
  no_runner=
  real=
  api --paginate "repos/$repo/actions/runs/$1/jobs?filter=all&per_page=100" > "$tmp/pages" || return 1
  jq -s '[.[].jobs[]]' "$tmp/pages" > "$tmp/jobs" || return 1
  # One line per unsuccessful job: its kind, its id, and for a job that may
  # never have had a runner the ids that can carry its annotation. A re-run
  # copies the jobs it leaves alone under new ids without annotations, and
  # keeps their times.
  jq -r --argjson attempt "$attempt" --arg step "$knock_on_step" '
    . as $all
    | .[]
    | select(.run_attempt == $attempt)
    | select(.conclusion != "success" and .conclusion != "skipped" and .conclusion != "neutral")
    | . as $job
    | if .conclusion == "cancelled" and (.runner_name // "") == "" and ((.steps // []) | length) == 0 then
        "candidate \(.id) " + ([.id] + [$all[] | select(
          .id != $job.id and .name == $job.name and .conclusion == "cancelled"
          and .started_at == $job.started_at and .completed_at == $job.completed_at) | .id]
          | map(tostring) | join(" "))
      elif .conclusion == "failure"
        and [(.steps // [])[] | select(.conclusion == "failure") | .name] == [$step] then
        "knock-on \(.id)"
      else
        "real \(.id)"
      end
  ' "$tmp/jobs" > "$tmp/sorted" || return 1
  while read -r kind job ids <&4; do
    case $kind in
      real) real=1 ;;
      candidate)
        found=
        for check in $ids; do
          api "repos/$repo/check-runs/$check/annotations?per_page=100" > "$tmp/notes" || return 1
          if jq -e --arg m "$not_acquired" 'any(.[]; .message // "" | contains($m))' "$tmp/notes" > /dev/null; then
            found=1
            break
          fi
        done
        if [ -n "$found" ]; then
          no_runner="$no_runner $job"
        else
          real=1
        fi
        ;;
    esac
  done 4< "$tmp/sorted"
}

# Whether the run is still current. Sets `stale` to the reason when it is not.
check_current() {
  stale=
  if [ "$event" = pull_request ]; then
    head_repo=$(jq -r '.head_repository.full_name // ""' "$tmp/run")
    head=$(encode "${head_repo%%/*}:$branch")
    api --paginate "repos/$repo/pulls?state=open&head=$head&per_page=100" > "$tmp/prs" || return 1
    if ! jq -se --arg sha "$sha" --arg from "$head_repo" \
      'any(.[][]; .head.sha == $sha and .head.repo.full_name == $from)' "$tmp/prs" > /dev/null; then
      stale="no open pull request has this head"
      return 0
    fi
    api --paginate "repos/$repo/actions/workflows/$workflow/runs?head_sha=$sha&event=pull_request&per_page=100" \
      > "$tmp/head_runs" || return 1
    if jq -se --slurpfile run "$tmp/run" '$run[0] as $run | any(.[].workflow_runs[];
        .head_repository.full_name == $run.head_repository.full_name
        and .head_branch == $run.head_branch and .run_number > $run.run_number)' "$tmp/head_runs" > /dev/null; then
      stale="a newer run has this head"
    fi
  elif [ "$workflow" = ci.yml ]; then
    case " $main_taken " in
      *" $workflow "*)
        stale="this sweep already takes another run on this branch"
        return 0
        ;;
    esac
    api "repos/$repo/actions/workflows/$workflow/runs?branch=$(encode "$branch")&per_page=100" \
      > "$tmp/branch_runs" || return 1
    if jq -e --argjson id "$id" 'any(.workflow_runs[]; .id != $id and .status != "completed")' \
      "$tmp/branch_runs" > /dev/null; then
      stale="another run on this branch is waiting or in progress"
    fi
  else
    api "repos/$repo/git/matching-refs/tags/$(encode "$branch")" > "$tmp/refs" || return 1
    object=$(jq -r --arg ref "refs/tags/$branch" \
      '.[] | select(.ref == $ref) | "\(.object.type) \(.object.sha)"' "$tmp/refs") || return 1
    if [ -z "$object" ]; then
      stale="the tag is gone"
      return 0
    fi
    target=${object#* }
    if [ "${object%% *}" = tag ]; then
      api "repos/$repo/git/tags/$target" > "$tmp/tag" || return 1
      target=$(jq -r '.object.sha' "$tmp/tag") || return 1
    fi
    if [ "$target" != "$sha" ]; then
      stale="the tag has moved"
    fi
  fi
}

# Handles the run in "$tmp/run".
handle() {
  sort_jobs "$id" || return 1
  [ -n "$no_runner" ] || return 0
  check_current || return 1
  if [ -n "$stale" ]; then
    say "$what: skipped, $stale"
    return 0
  fi
  if [ -z "$real" ]; then
    plan="the failed jobs, a job got no runner"
    endpoint="repos/$repo/actions/runs/$id/rerun-failed-jobs"
  else
    # GitHub takes one re-run of a run at a time; the next sweep takes the next.
    set -- $no_runner
    plan="job $1 alone, it got no runner and another job failed"
    endpoint="repos/$repo/actions/jobs/$1/rerun"
  fi
  if [ "$dry_run" = false ]; then
    api -X POST "$endpoint" > /dev/null || return 1
    say "$what: re-running $plan"
  else
    say "$what: would re-run $plan"
  fi
  if [ "$event" = push ] && [ "$workflow" = ci.yml ]; then
    main_taken="$main_taken $workflow"
  fi
}

since=$(encode ">=$(jq -nr 'now - 86400 | todate')")
for workflow in ci.yml release.yml; do
  if ! api --paginate "repos/$repo/actions/workflows/$workflow/runs?created=$since&status=failure&per_page=100" \
    > "$tmp/list" ||
    ! jq -c --argjson max "$max_attempts" '.workflow_runs[]
      | select(.conclusion == "failure" and .run_attempt < $max
        and (.event == "pull_request" or .event == "push"))' "$tmp/list" > "$tmp/runs"; then
    say "$workflow: the run list could not be read"
    failed=1
    continue
  fi
  while IFS= read -r line <&3; do
    printf '%s\n' "$line" > "$tmp/run"
    id=$(jq -r '.id' "$tmp/run")
    attempt=$(jq -r '.run_attempt' "$tmp/run")
    event=$(jq -r '.event' "$tmp/run")
    sha=$(jq -r '.head_sha' "$tmp/run")
    branch=$(jq -r '.head_branch // ""' "$tmp/run")
    what="run $id ($workflow, attempt $attempt)"
    if ! handle; then
      say "$what: an API call failed"
      failed=1
    fi
  done 3< "$tmp/runs"
done

if [ "$said" = 0 ]; then
  say "Nothing to do: no failed run has a job that got no runner."
fi
exit "$failed"
