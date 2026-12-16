#!/usr/bin/env bash
# Tests for examples/claude-plugin/scripts/check-serve.sh (TAN-972). Each case
# runs the script as a process with stub `tandem`, `curl` and `uname` first on
# PATH, so nothing touches the network. Run: `bash Scripts/test_check_serve.sh`.
set -u

repo=$(git rev-parse --show-toplevel 2>/dev/null || pwd)
script="$repo/examples/claude-plugin/scripts/check-serve.sh"

pass=0
fail=0
ok() { pass=$((pass + 1)); echo "ok: $1"; }
no() { fail=$((fail + 1)); echo "NOT OK: $1" >&2; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# run_case <installed> <latest> <uname> [env args]: sets $out and $code.
run_case() {
  local installed=$1 latest=$2 un=$3
  shift 3
  local d="$tmp/case.$RANDOM"
  mkdir -p "$d/bin" "$d/cache/tandem"
  printf '#!/bin/sh\necho "tandem %s"\n' "$installed" >"$d/bin/tandem"
  printf '#!/bin/sh\necho "%s"\n' "$un" >"$d/bin/uname"
  # /health answers; / carries the same version as the binary.
  printf '#!/bin/sh\necho "<html data-version=\\"%s\\">"\n' "$installed" >"$d/bin/curl"
  chmod +x "$d/bin/tandem" "$d/bin/uname" "$d/bin/curl"
  printf '%s\n' "$latest" >"$d/cache/tandem/latest-release"
  out=$(env PATH="$d/bin:$PATH" XDG_CACHE_HOME="$d/cache" "$@" sh "$script" 2>&1)
  code=$?
}

run_case 3.3.0 3.4.0 Linux
[[ $code -eq 0 && "$out" == *'tandem update'* && "$out" != *install.sh* ]] && ok "3.3.0 with a newer release says tandem update" || no "3.3.0 newer: $out"

run_case 3.10.0 3.11.0 Darwin
[[ "$out" == *'tandem update'* && "$out" != *install.sh* ]] && ok "3.10.0 counts as newer than 3.3.0" || no "3.10.0: $out"

run_case 3.2.0 3.4.0 Linux
[[ $code -eq 0 && "$out" == *install.sh* && "$out" != *'run `tandem update`'* ]] && ok "3.2.0 keeps the installer line" || no "3.2.0: $out"

run_case 3.3.0 3.4.0 MINGW64_NT-10.0
[[ $code -eq 0 && "$out" == *install.sh* && "$out" != *'run `tandem update`'* ]] && ok "Windows shell keeps the installer line" || no "MINGW: $out"

run_case 3.3.0 3.3.0 Linux
[[ $code -eq 0 && -z "$out" ]] && ok "installed equal to latest is silent" || no "equal: $out"

run_case 3.2.0 9.0.0 Linux TANDEM_NO_UPDATE_CHECK=1
[[ $code -eq 0 && -z "$out" ]] && ok "TANDEM_NO_UPDATE_CHECK=1 is silent" || no "no-check: $out"

echo "$pass passed, $fail failed"
[[ $fail -eq 0 ]]
