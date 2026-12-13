#!/bin/sh
# The release notes (7B005267, BCE67BAE): what shipped, not a fixed tag line,
# grouped by kind: breaking changes, features, bugs and fixes, docs and infra,
# with an explicit "Other (unclassified)" fallback. A PR carrying the label
# `breaking` (the set docs/versioning.md names: a renamed or removed tool,
# parameter, flag, field, exit code, variable or route, or a change in what
# one means) leads the notes under "Breaking changes", whatever else it is.
# Only that exact label puts a PR there, never a title's words.
#
# Usage: Scripts/release-notes.sh <new-tag> — run from a checkout that has the
# tags. Prints the body to stdout: the fixed lead line plus one section per
# kind, in the fixed order above, empty sections omitted. The GitHub release
# body is this output. A release cut files no note: the capture layer and its
# verb left the CLI (ADR 0045), so the script writes nothing anywhere else.
# Retrofiling a release is the same call: Scripts/release-notes.sh v0.25.0.
#
# A patch tag (TAN-982) is a cherry-pick of a Dependabot merge, cut from the
# previous tag and merged back into `main` with `-s ours`. Its notes list only
# the PR merges its `(cherry picked from commit <sha>)` trailers name. The next
# minor's notes list every PR merged on `main` since the last minor or major,
# less the merge-back PRs and the PRs a patch in the range already listed.
#
# Classification is mechanical, first match wins: the PR's labels, then the
# words of its title. A title whose words say nothing falls back to the merge
# subject's branch area — the last segment of `board/<area>`, the slug the
# board names the work by — so a title like "todo archive --id: archive one
# ticket" still lands through `board/sessions-migration`. A PR whose labels,
# words and branch area all say nothing lands in Other, never in a guess.
# Words that place a PR:
#   bugs/fixes — fix(es|ed), bug(s), repair(s), correct(s), regression,
#                crash(es), harden(s), tighten(s), reject(s), restore(s)
#   features   — add(s), feat|feature, introduce(s), new, support(s), expose(s),
#                wire(s), teach(es), ship(s), retire(s), remove(s), rename(s),
#                store(s), sqlite, database(s), migration(s), cli, app(s),
#                window(s), watcher(s), board
#   docs/infra — doc(s), readme, prose, skill(s), adr, ci, workflow, release,
#                script(s), help, contract, test(s), build, sprint(s)
#
# The area words are the product's own nouns — the store, the app and its
# window, the board — so they read as features; `sprint` names the skill and
# its records, which is prose, so it reads as infra. The area is scanned
# without its `board/` prefix: the prefix is every branch's, not a word.
set -eu

new=${1:?usage: release-notes.sh <new-tag>}
shift
if [ "$#" -gt 0 ]; then
  echo "release-notes.sh: unknown argument: $1 (usage: release-notes.sh <new-tag>)" >&2
  exit 2
fi

version=${new#v}

# A patch tag (TAN-982) sits on a cherry-pick of a Dependabot merge, cut from
# the previous tag by the patch-release workflow, so its own commit carries the
# `(cherry picked from commit <sha>)` trailer `git cherry-pick -x` writes. The
# trailer's sha names the PR merge on `main` that the patch carries.
picked_marker='(cherry picked from commit '
is_patch_tag() {
  git log -1 --format=%B "$1" | grep -qF -- "$picked_marker"
}
# The shas named by the trailers of the commits in a range.
picked_shas() {
  git log "$@" --no-merges --format=%B \
    | sed -n 's/^(cherry picked from commit \([0-9a-f]\{40\}\))$/\1/p'
}

# The previous release tag: the nearest tag behind the new one. A patch tag is
# never the previous one of a patch or a minor, because the merge-back brings
# it behind `main`'s head while its change is already on `main`: the walk steps
# over it, so a minor's range still starts at the last minor or major.
prev=$(git describe --tags --abbrev=0 "$new^" 2>/dev/null || true)
while [ -n "$prev" ] && ! is_patch_tag "$new" && is_patch_tag "$prev"; do
  prev=$(git describe --tags --abbrev=0 "$prev^" 2>/dev/null || true)
done
if [ -z "$prev" ]; then
  echo "release-notes.sh: no tag precedes $new" >&2
  exit 1
fi

# The lead line is user-facing and names every platform the release publishes:
# the staged installer verifies the archive's digest before it writes anything
# and covers macOS (arm64, x86_64) and Linux (x86_64, arm64), and Windows downloads the zip.
lead="Tandem $version for macOS (arm64, x86_64), Linux (x86_64, arm64) and Windows x86_64. Install: curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh (macOS and Linux), or download tandem-$version-windows-x86_64.zip from https://github.com/gianniacquisto/tandem/releases/latest (Windows)."

# The integration tip a tag names. The tags before the flip sit on `dev`'s
# head, which is their own tip, or on a `release/vX.Y.Z` merge of `dev` into
# `main`, which needs its second parent. The tags after it sit on `main`'s
# head, the merge the batch landed on, and resolve to themselves: `main` is
# the integration branch now, so there is no second parent to walk. Every
# shape is read, because the tags before the flip are history the notes still
# describe.
integration_tip() {
  case "$(git log -1 --format=%s "$1")" in
    "Merge pull request #"*" from "*"/dev" \
      | "Merge pull request #"*" from "*"/release/"* \
      | "Merge branch 'dev'"* \
      | "Merge branch 'release/"*)
      git rev-parse "$1^2" ;;
    *)
      git rev-parse "$1" ;;
  esac
}

prevTip=$(integration_tip "$prev")
newTip=$(integration_tip "$new")

# The kind a merged PR belongs to. Labels outrank the title's words because a
# label is someone's stated intent; the words are the fallback.
classify() {
  labels=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
  # `breaking` is matched as a whole label, so `non-breaking` stays out.
  case ",$labels," in
    *,breaking,*) printf 'breaking\n'; return ;;
  esac
  case "$labels" in
    *bug*|*fix*) printf 'fixes\n'; return ;;
    *feature*|*enhancement*) printf 'features\n'; return ;;
    *doc*|*infra*|*ci*|*chore*|*refactor*|*test*) printf 'infra\n'; return ;;
  esac
  # Everything that is not a letter or a digit becomes a space, so the scan
  # below reads whole words and cannot match inside one.
  words=$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]' | tr -c '[:alnum:]' ' ')
  for word in $words; do
    case "$word" in
      fix|fixes|fixed|bug|bugs|repair|repairs|correct|corrects|regression|crash|crashes|harden|hardens|tighten|tightens|reject|rejects|restore|restores)
        printf 'fixes\n'; return ;;
      add|adds|feat|feature|introduce|introduces|new|support|supports|expose|exposes|wire|wires|teach|teaches|ship|ships|retire|retires|remove|removes|rename|renames|store|stores|sqlite|database|databases|migration|migrations|cli|app|apps|window|windows|watcher|watchers|board)
        printf 'features\n'; return ;;
      doc|docs|readme|prose|skill|skills|adr|ci|workflow|release|script|scripts|help|contract|test|tests|build|sprint|sprints)
        printf 'infra\n'; return ;;
    esac
  done
  printf 'other\n'
}

# The integration branch's own merges between the tags: the PR merges.
# --first-parent keeps the union merges a PR branch carries when the
# integration branch moves under it ("Merge dev into board/…") out of the
# list, and the tip resolution above keeps the release merge itself out.
if is_patch_tag "$new"; then
  # A patch lists the PR merges its trailers name, and nothing else.
  subjects=""
  for picked in $(picked_shas "$prev..$new" --first-parent); do
    subjects="$subjects$(git log -1 --format=%s "$picked")
"
  done
else
  # A minor or major lists every PR merged on the trunk since the last minor or
  # major, less two kinds: the merge-back PRs that carry a patch tag's ancestry
  # (head `merge-back/v*`), and the PRs a patch in the range already listed.
  patched=$(picked_shas "$prevTip..$newTip")
  subjects=$(git log "$prevTip..$newTip" --first-parent --merges --format='%H %s' \
    | while IFS= read -r line; do
        merge=${line%% *}
        subject=${line#* }
        if printf '%s\n' "$subject" | grep -qF '/merge-back/v'; then continue; fi
        if printf '%s\n' "$patched" | grep -qxF "$merge"; then continue; fi
        printf '%s\n' "$subject"
      done)
fi

if [ -z "$subjects" ]; then
  printf '%s\n' "$lead"
  exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
for kind in breaking features fixes infra other; do : > "$tmp/$kind"; done
tab=$(printf '\t')

printf '%s\n' "$subjects" | while IFS= read -r subject; do
  [ -n "$subject" ] || continue
  case "$subject" in
    "Merge pull request #"*" from "*)
      num=${subject#*#}; num=${num%% *}
      branch=${subject##*from }
      branch=${branch#*/}
      meta=""
      gh_cmd=${RELEASE_NOTES_GH:-gh}
      if [ -n "$gh_cmd" ] && command -v "$gh_cmd" >/dev/null 2>&1; then
        # `<title>\t<label,label>` — one call per PR for both fields.
        meta=$("$gh_cmd" pr view "$num" --json title,labels \
          --jq '[.title, ([.labels[].name] | join(","))] | @tsv' 2>/dev/null || true)
      fi
      title=""
      labels=""
      if [ -n "$meta" ]; then
        title=${meta%%"$tab"*}
        labels=${meta#*"$tab"}
        [ "$labels" = "$meta" ] && labels=""
      fi
      # The area the branch names — `board/<area>`, so its last segment. The
      # prefix is every board branch's and is never scanned as a word.
      area=${branch##*/}
      if [ -n "$title" ]; then
        bullet="- #$num $title"
        kind=$(classify "$labels" "$title")
        if [ "$kind" = other ]; then
          # The title's words said nothing: the branch area gets the next say.
          kind=$(classify "" "$area")
        fi
      else
        bullet="- #$num ($branch)"
        kind=$(classify "" "$area")
      fi
      printf '%s\n' "$bullet" >> "$tmp/$kind"
      ;;
    *)
      kind=$(classify "" "$subject")
      printf -- '- %s\n' "$subject" >> "$tmp/$kind"
      ;;
  esac
done

: > "$tmp/sections"
for kind in breaking features fixes infra other; do
  [ -s "$tmp/$kind" ] || continue
  case "$kind" in
    breaking) heading="## Breaking changes" ;;
    features) heading="## Features" ;;
    fixes) heading="## Bugs and fixes" ;;
    infra) heading="## Docs and infra" ;;
    other) heading="## Other (unclassified)" ;;
  esac
  printf '\n%s\n\n' "$heading" >> "$tmp/sections"
  cat "$tmp/$kind" >> "$tmp/sections"
done

printf '%s\n' "$lead"
cat "$tmp/sections"
