#!/bin/sh
# The next patch tag (TAN-982): the tag is the version authority, so the
# release after a cargo Dependabot merge is the highest `vX.Y.Z` tag plus one
# patch, found by semver order and never by date or by `rust/Cargo.toml`.
#
# Usage: Scripts/next-patch.sh [<merge-sha>] - run from a checkout that has the
# tags (the workflow fetches them). Prints one line, `<highest> <next>`, for
# example `v3.10.0 v3.10.1`.
#
# It exits non-zero, with the reason on stderr, when there is nothing to cut:
#   1  the next tag already exists, locally or on origin (two merges raced);
#   3  <merge-sha> is already in a tag: a tag's history holds the commit, or
#      carries the `(cherry picked from commit <sha>)` trailer
#      `git cherry-pick -x` writes, so a re-run of the same merge cuts nothing.
#   2  usage, or no `vX.Y.Z` tag at all.
set -eu

sha=${1:-}
if [ "$#" -gt 1 ]; then
  echo "next-patch.sh: usage: next-patch.sh [<merge-sha>]" >&2
  exit 2
fi

highest=$(git tag --list 'v[0-9]*' --sort=-v:refname \
  | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | head -n 1 || true)
if [ -z "$highest" ]; then
  echo "next-patch.sh: no vX.Y.Z tag to count from" >&2
  exit 2
fi

base=${highest#v}
major=${base%%.*}
rest=${base#*.}
minor=${rest%%.*}
patch=${rest#*.}
next="v$major.$minor.$((patch + 1))"

if git rev-parse -q --verify "refs/tags/$next" >/dev/null; then
  echo "next-patch.sh: $next already exists" >&2
  exit 1
fi
if git remote get-url origin >/dev/null 2>&1 \
  && git ls-remote --exit-code --tags origin "refs/tags/$next" >/dev/null 2>&1; then
  echo "next-patch.sh: $next already exists on origin" >&2
  exit 1
fi

if [ -n "$sha" ]; then
  full=$(git rev-parse --verify "$sha^{commit}")
  if [ -n "$(git tag --contains "$full" --list 'v[0-9]*')" ] \
    || [ -n "$(git log --tags --fixed-strings --grep="(cherry picked from commit $full)" -n 1 --format=%H)" ]; then
    echo "next-patch.sh: $full is already in a tag" >&2
    exit 3
  fi
fi

printf '%s %s\n' "$highest" "$next"
