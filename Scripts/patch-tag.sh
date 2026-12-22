#!/bin/sh
# The tag a merged backport gets (TAN-1001): the next patch of the release line
# it merged into.
#
# Usage: Scripts/patch-tag.sh <merge-sha> <release/X.Y>
# Run from a checkout that has origin's branches and every tag. Prints the tag,
# for example `v3.4.1`.
#
# Exits non-zero with the reason on stderr:
#   3  nothing to tag: the merge is already in a tag, or a newer release exists,
#      and only the latest release gets patches (docs/versioning.md);
#   1  something is wrong: the merge is not on the branch, or the branch does
#      not hold the latest tag;
#   2  usage.
set -eu

if [ "$#" -ne 2 ]; then
  echo "patch-tag.sh: usage: patch-tag.sh <merge-sha> <release/X.Y>" >&2
  exit 2
fi
branch=$2
line=${branch#release/}
if ! printf '%s' "$branch" | grep -Eq '^release/[0-9]+\.[0-9]+$'; then
  echo "patch-tag.sh: $branch is not a release/X.Y branch" >&2
  exit 2
fi
sha=$(git rev-parse --verify "$1^{commit}")

if ! git merge-base --is-ancestor "$sha" "origin/$branch"; then
  echo "patch-tag.sh: $sha is not on $branch" >&2
  exit 1
fi

# Exits 3 itself when the merge is already in a tag.
out=$(sh "$(dirname "$0")/next-patch.sh" "$sha")
prev=${out% *}
next=${out#* }
if [ "${prev%.*}" != "v$line" ]; then
  echo "patch-tag.sh: the latest release is $prev, so $branch gets no more patches" >&2
  exit 3
fi
if ! git merge-base --is-ancestor "refs/tags/$prev" "$sha"; then
  echo "patch-tag.sh: $sha does not hold $prev" >&2
  exit 1
fi
printf '%s\n' "$next"
