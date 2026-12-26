#!/usr/bin/env bash
# Self-test of deployed-suite.sh with a stand-in for docker that prints its arguments: which addresses are refused, and
# what a suite may send to production. Run by `make deployed-suite-selftest`.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/deployed-suite.sh"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
printf '#!/bin/sh\nprintf "%%s\\n" "$@"\n' >"$scratch/docker"
chmod +x "$scratch/docker"
export PATH="$scratch:$PATH" K6_IMAGE=k6-image SCHEMATHESIS_IMAGE=schemathesis-image

fail() {
  echo "test_deployed_suite: $1" >&2
  exit 1
}

# run <status> <site> <allow http> <argument>...: the arguments of docker go to $scratch/out.
run() {
  local wanted="$1" site="$2" allow="$3" status=0
  shift 3
  SITE_URL="$site" ALLOW_HTTP="$allow" "$script" "$@" >"$scratch/out" 2>/dev/null || status=$?
  [ "$status" = "$wanted" ] || fail "'$*' with the address '$site' ended with $status, not $wanted"
}
sent() { grep -qxF -- "$1" "$scratch/out" || fail "docker did not get $1"; }
not_sent() { ! grep -qxF -- "$1" "$scratch/out" || fail "docker got $1"; }

for site in '' 'http://api.example' 'https://api.example/path' 'https://user:pass@api.example' 'https://api.example;id' \
  "https://x' in *) echo INJECTED;; esac; case '" $'https://api.example\nhttps://other.example'; do
  run 2 "$site" '' smoke
  [ ! -s "$scratch/out" ] || fail "the address '$site' started docker"
done

run 0 'http://localhost:8080' 1 smoke
sent 'BASE_URL=http://localhost:8080'

run 0 'https://api.example/' '' smoke
sent 'BASE_URL=https://api.example'
sent 'READ_ONLY='
run 0 'https://api.example/' '' smoke --prod-safe
sent 'READ_ONLY=1'

excluded='--exclude-path-regex=^/api/(auth/social|oauth/authorize)'
run 0 'https://api.example' '' schemathesis
sent '--include-method=GET'
not_sent "$excluded"
run 0 'https://api.example' '' schemathesis --prod-safe
sent '--include-method=GET'
sent "$excluded"

run 2 'https://api.example' '' other
run 2 'https://api.example' '' smoke --other
echo 'test_deployed_suite: ok'
