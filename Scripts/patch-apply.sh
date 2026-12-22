#!/bin/sh
# Put one Dependabot merge on a release line (TAN-1001): a new branch at
# <start> with one commit that carries the merge's change and the
# `(cherry picked from commit <sha>)` trailer the tag and notes scripts read.
#
# Usage: patch-apply.sh <merge-sha> <start> <branch>
# Run it from a copy outside the checkout, next to lock-bumps.sh: it switches
# to an older tree, which may not hold these scripts. Prints one line saying
# how the change was applied. Exits non-zero, with the branch back at <start>,
# when it neither cherry-picks nor rebuilds.
#
# The commit takes the merge's dates, so a second run on the same start makes
# the same commit and its push is a no-op.
set -eu

if [ "$#" -ne 3 ]; then
  echo "patch-apply.sh: usage: patch-apply.sh <merge-sha> <start> <branch>" >&2
  exit 2
fi
sha=$(git rev-parse --verify "$1^{commit}")
start=$(git rev-parse --verify "$2^{commit}")
branch=$3
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM

GIT_COMMITTER_DATE=$(git log -1 --format=%cI "$sha")
GIT_AUTHOR_DATE=$(git log -1 --format=%aI "$sha")
export GIT_COMMITTER_DATE GIT_AUTHOR_DATE

git switch -q --no-track -c "$branch" "$start"

# Git can apply a lock hunk cleanly and still leave a lock that does not fit
# the manifests, when the line lacks an earlier update. Cargo would then
# resolve again in every later build, so what ships is not what was tested.
lock_fits() { (cd rust && cargo metadata --locked --format-version 1 >/dev/null); }

# `<name> <version>` for every package in a lock.
pairs() {
  awk '
    /^name = "/ { gsub(/^name = "|"$/, ""); name = $0; next }
    /^version = "/ && name != "" { gsub(/^version = "|"$/, ""); print name, $0; name = "" }
  ' "$1" | LC_ALL=C sort -u
}
# The versions of crate $1 in the pairs file $2, one a line.
versions() { awk -v name="$1" '$1 == name { print $2 }' "$2"; }

# Take the manifest changes and move the bumped crates, plus only what those
# need, never the whole lock.
rebuild() {
  git diff "$sha^1" "$sha" -- '*Cargo.toml' > "$work/manifests.patch"
  git show "$sha^1:rust/Cargo.lock" > "$work/old.lock"
  git show "$sha:rust/Cargo.lock" > "$work/new.lock"
  pairs "$work/old.lock" > "$work/old"
  pairs "$work/new.lock" > "$work/new"
  pairs rust/Cargo.lock > "$work/line"
  if [ -s "$work/manifests.patch" ]; then git apply "$work/manifests.patch" || return 1; fi
  sh "$here/lock-bumps.sh" "$work/old.lock" "$work/new.lock" > "$work/bumps" || return 1
  while read -r name old new; do
    # The line may hold another version than the PR moved from: an earlier
    # update never reached it, or a bump above already moved this crate.
    pairs rust/Cargo.lock > "$work/now"
    held=$(versions "$name" "$work/now")
    if [ -z "$held" ] || printf '%s\n' "$held" | grep -qxF "$new"; then continue; fi
    if printf '%s\n' "$held" | grep -qxF "$old"; then held=$old; fi
    (cd rust && cargo update -p "$name@$held" --precise "$new") >&2 || return 1
  done < "$work/bumps"
  # A manifest change with no bumped crate still has to reach the lock.
  (cd rust && cargo metadata --format-version 1 >/dev/null) || return 1

  # Cargo moves what a bump needs to the newest release. Bring each of those to
  # main's version where there is one, so the line never runs ahead of main.
  pairs rust/Cargo.lock > "$work/now"
  LC_ALL=C comm -23 "$work/now" "$work/line" | LC_ALL=C comm -23 - "$work/new" > "$work/extra"
  while read -r name version; do
    want=$(versions "$name" "$work/new")
    if [ "$(printf '%s\n' "$want" | grep -c .)" -ne 1 ]; then continue; fi
    (cd rust && cargo update -p "$name@$version" --precise "$want") >&2 || true
  done < "$work/extra"

  # lock-bumps.sh leaves out a crate with several versions. The notes will say
  # the PR shipped, so each version it brought must be here, for every crate
  # the line holds.
  pairs rust/Cargo.lock > "$work/now"
  LC_ALL=C comm -13 "$work/old" "$work/new" > "$work/brought"
  while read -r name version; do
    if [ -z "$(versions "$name" "$work/line")" ]; then continue; fi
    if ! grep -qxF "$name $version" "$work/now"; then
      echo "patch-apply.sh: the rebuilt lock lacks $name $version, which the merge brought" >&2
      return 1
    fi
  done < "$work/brought"

  if git diff --quiet; then return 1; fi
  lock_fits || return 1
  git commit -q -a -m "$(git log -1 --format=%s "$sha")" -m "(cherry picked from commit $sha)"
}

if git cherry-pick -x -m 1 "$sha" >&2; then
  if lock_fits; then
    echo "the cherry-pick applied"
    exit 0
  fi
  why="the cherry-pick left a lock that does not fit"
else
  git cherry-pick --abort >&2 || true
  why="the cherry-pick did not apply"
fi
git reset -q --hard "$start"
if rebuild; then
  echo "$why, so the lock was rebuilt for: $(tr '\n' ';' < "$work/bumps")"
  exit 0
fi
git reset -q --hard "$start"
echo "patch-apply.sh: $why, and the lock does not rebuild on $start" >&2
exit 1
