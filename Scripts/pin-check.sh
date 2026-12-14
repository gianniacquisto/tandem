#!/bin/sh
# Should the Claude Code plugin's pin move to a release (TAN-983)?
#
# Usage: Scripts/pin-check.sh <version> - X.Y.Z without the leading v, run from
# a checkout of main. It only reads: Scripts/pin-plugin.sh stays the one writer
# of the ref.
#
# Prints nothing when the pin should move, and one line saying why not when
# .claude-plugin/marketplace.json already names v<version> or a higher tag, by
# semver order: a patch released after a newer minor never moves the pin back.
# A ref that is not vX.Y.Z (`main`, before the first pin) is moved.
#
# Exit 0 either way; 1 when the manifest does not hold exactly one ref, and 2
# on usage.
set -eu

version=${1:-}
if [ "$#" -ne 1 ] || printf '%s' "$version" | grep -Eqv '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "pin-check.sh: usage: pin-check.sh <X.Y.Z>" >&2
  exit 2
fi

root=$(git rev-parse --show-toplevel)
manifest="$root/.claude-plugin/marketplace.json"
ref=$(sed -n 's/.*"ref": "\([^"]*\)".*/\1/p' "$manifest")
if [ -z "$ref" ] || [ "$(printf '%s\n' "$ref" | wc -l)" -ne 1 ]; then
  echo "pin-check.sh: expected one \"ref\" in $manifest" >&2
  exit 1
fi

if [ "$ref" = "v$version" ]; then
  echo "marketplace.json already names v$version."
elif printf '%s' "$ref" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$'; then
  highest=$(printf '%s\n%s\n' "${ref#v}" "$version" | sort -t . -k1,1n -k2,2n -k3,3n | tail -n 1)
  if [ "$highest" != "$version" ]; then
    echo "v$version is lower than the $ref marketplace.json names."
  fi
fi
