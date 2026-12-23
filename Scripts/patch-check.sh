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
# patch carries only dependency updates. So is a commit that holds a person's
# work (TAN-990): another author or committer, a co-author, or a merge that
# resolves a conflict or adds a change. That keeps accidents out of a patch and
# is not a security boundary: a person with push access can forge an author.
# A git command that fails exits non-zero, never as "nothing found".
set -eu

sha=${1:?usage: patch-check.sh <merge-sha>}
changed=$(git diff --name-only "$sha^1" "$sha")
others=$(printf '%s' "$changed" | grep -vE '(^|/)Cargo\.(toml|lock)$' || true)
if [ -n "$others" ]; then
  echo "changes more than Cargo.toml and Cargo.lock: $(printf '%s' "$others" | tr '\n' ' ')"
  exit 0
fi
# Says why one commit keeps the merge out of a patch, and stops.
refuse() {
  printf '%s. A person decides whether that ships in a patch (docs/releasing.md).\n' "$1"
  exit 0
}

commits=$(git rev-list "$sha^1..$sha")
for commit in $commits; do
  parents=$(git show -s --format=%P "$commit")
  short=$(git show -s --format=%h "$commit")
  author=$(git show -s --format=%an "$commit")
  case $parents in
    *' '*' '*)
      refuse "carries a merge of more than two branches: $short by $author"
      ;;
    *' '*)
      # Empty when git's own merge of the parents gives the same tree, which is
      # what "Update branch" leaves.
      resolved=$(git show --remerge-diff --format= --name-only "$commit")
      [ -z "$resolved" ] ||
        refuse "carries a merge that resolves a conflict or adds a change: $short by $author"
      ;;
    *)
      email=$(git show -s --format=%ce "$commit")
      committer=$(git show -s --format=%cn "$commit")
      [ "$author" = 'dependabot[bot]' ] ||
        refuse "carries a commit that is not Dependabot's: $short by $author"
      [ "$email" = 'noreply@github.com' ] ||
        refuse "carries a commit that is not Dependabot's: $short by $author, committed by $committer"
      body=$(git show -s --format=%B "$commit")
      others=$(printf '%s\n' "$body" | tr -d '\r' | awk '
        tolower($0) ~ /^co-authored-by:/ {
          sub(/^[^:]*:[ \t]*/, ""); sub(/[ \t]*<[^<>]*>[ \t]*$/, "")
          if ($0 != "dependabot[bot]") names = names (names == "" ? "" : ", ") $0
        }
        END { print names }
      ')
      [ -z "$others" ] ||
        refuse "carries a commit that is not Dependabot's alone: $short by $author, co-authored by $others"
      ;;
  esac
done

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
