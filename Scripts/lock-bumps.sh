#!/bin/sh
# The crates a Cargo.lock change bumped (TAN-982): for the fallback that
# rebuilds a Dependabot lock change on an older tag with
# `cargo update -p <name>@<old> --precise <new>`, one crate at a time, so the
# patch carries the PR's bumps and nothing else.
#
# Usage: Scripts/lock-bumps.sh <old-Cargo.lock> <new-Cargo.lock>
# Prints `<name> <old> <new>` per crate whose single version changed, sorted.
# A crate that appears, vanishes or holds several versions is left out: cargo
# adds and drops those itself once the manifest change is applied.
set -eu

old=${1:?usage: lock-bumps.sh <old-Cargo.lock> <new-Cargo.lock>}
new=${2:?usage: lock-bumps.sh <old-Cargo.lock> <new-Cargo.lock>}

pairs() {
  awk '
    /^name = "/ { gsub(/^name = "|"$/, ""); name = $0; next }
    /^version = "/ && name != "" { gsub(/^version = "|"$/, ""); print name, $0; name = "" }
  ' "$1" | sort -u
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
pairs "$old" > "$tmp/old"
pairs "$new" > "$tmp/new"

awk '
  NR == FNR { count_old[$1]++; ver_old[$1] = $2; next }
  { count_new[$1]++; ver_new[$1] = $2 }
  END {
    for (n in count_new)
      if (count_old[n] == 1 && count_new[n] == 1 && ver_old[n] != ver_new[n])
        print n, ver_old[n], ver_new[n]
  }
 ' "$tmp/old" "$tmp/new" | sort
