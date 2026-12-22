#!/bin/sh
# May this Dependabot merge be cut as a patch (TAN-988)? A patch never carries
# a breaking change and a major is a person's call, so a merge that a person
# clicked through for a semver-major update cuts nothing. The update type is
# the one Dependabot writes into its commit message, which is what the
# auto-merge gate reads too.
#
# Usage: Scripts/patch-check.sh <merge-sha>
# Reads the Dependabot commits the merge brought in: `<sha>^1..<sha>`, which is
# the single commit itself when the PR was squashed or rebased. Prints nothing
# when every update is semver patch or minor, else one line saying why the
# merge cuts no patch. It fails closed: an update with no type, an unknown
# type, or no update listed at all is a reason too. So is a file other than a
# Cargo.toml or Cargo.lock: a person can push to a Dependabot branch, and a
# patch carries only dependency updates.
set -eu

sha=${1:?usage: patch-check.sh <merge-sha>}
others=$(git diff --name-only "$sha^1" "$sha" | grep -vE '(^|/)Cargo\.(toml|lock)$' || true)
if [ -n "$others" ]; then
  echo "changes more than Cargo.toml and Cargo.lock: $(printf '%s' "$others" | tr '\n' ' ')"
  exit 0
fi
messages=$(git log --author='dependabot\[bot\]' --format=%B "$sha^1..$sha")

# One line per listed dependency: `<name> <update-type>`, `unknown` when the
# entry names no type.
updates=$(printf '%s\n' "$messages" | tr -d '\r' | awk '
  function flush() { if (name != "") print name, (type == "" ? "unknown" : type); name = ""; type = "" }
  /^- dependency-name: / { flush(); name = $3; next }
  /^  update-type: / && name != "" { type = $2; next }
  /^\.\.\.$/ { flush() }
  END { flush() }
')

if [ -z "$updates" ]; then
  echo "lists no update type, so it may carry a major: a person decides that release."
  exit 0
fi

printf '%s\n' "$updates" | awk '
  $2 != "version-update:semver-patch" && $2 != "version-update:semver-minor" {
    bad = bad (bad == "" ? "" : ", ") $1 " (" $2 ")"
  }
  END {
    if (bad != "")
      print "carries an update that is not semver patch or minor: " bad ". A major or unknown update is a person'"'"'s call."
  }
'
