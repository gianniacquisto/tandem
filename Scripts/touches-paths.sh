#!/bin/bash
# Did this pull request touch any of these paths? (TAN-987)
#
# Usage: Scripts/touches-paths.sh <prefix-or-file>...
#
# The inverse of changed-paths.sh: it prints `true` when any changed file
# matches an argument (a directory prefix ending in `/`, an exact file, or a
# glob such as `rust/*Cargo.toml`, whose `*` also crosses `/`). Outside a pull
# request it prints `false`. On a pull request any doubt (no parent, an empty
# diff, a git failure) prints `true`, so doubt costs builds, never coverage.
set -u

if [ "${GITHUB_EVENT_NAME:-}" != "pull_request" ]; then
  echo false
  exit 0
fi

# --no-renames: a file moved away from a listed path still names that path.
if ! files=$(git diff --no-renames --name-only HEAD^1 HEAD 2>/dev/null) || [ -z "$files" ]; then
  echo true
  exit 0
fi

while IFS= read -r file; do
  for wanted in "$@"; do
    case "$wanted" in
      */) case "$file" in "$wanted"*) echo true; exit 0 ;; esac ;;
      # Unquoted, so a `*` in the argument is a pattern.
      *) case "$file" in $wanted) echo true; exit 0 ;; esac ;;
    esac
  done
done <<EOF2
$files
EOF2
echo false
