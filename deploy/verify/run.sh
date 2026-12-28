#!/bin/sh
# Check a deployed service from outside the cluster (docs/operations.md, "Checking a deployed service").
#
# Usage: make verify-deployed VERIFY_URL=https://host [WRITES=true]
#        deploy/verify/run.sh URL [--writes]
#
# Lanes, all of which must run and pass:
#   read          GET of each path of deploy/verify/smoke/paths.txt, through readonly.sh
#   smoke         deploy/chart/files/gate.js, the script of the post-sync gate, in k6
#   schemathesis  the OpenAPI snapshot against the service
# Without --writes every lane sends GET or HEAD only, so it may run against prod. The public route
# of a service serves only its API paths, so the smoke lane needs the Service itself (a port-forward).
# Exit status: 0 every lane passed; 1 a lane failed or could not run, named; 2 usage error.
set -eu

if [ $# -lt 1 ] || [ $# -gt 2 ] || [ "${2:---writes}" != --writes ] ||
  ! printf '%s\n' "$1" | grep -qE '^https?://[^[:space:]]+$'; then
  echo "usage: make verify-deployed VERIFY_URL=http(s)://host[:port] [WRITES=true]" >&2
  exit 2
fi
url=${1%/}
# Only the argument counts: an exported variable must not make a check of prod write.
writes=false
[ $# -eq 1 ] || writes=true
root=$(cd "$(dirname "$0")/../.." && pwd)
docker=${DOCKER:-docker}

lane_read() {
  list="$root/deploy/verify/smoke/paths.txt"
  [ -r "$list" ] || return 1
  checked=0
  wrong=0
  while read -r path status || [ -n "$path" ]; do
    case $path in '' | '#'*) continue ;; esac
    "$root/deploy/verify/readonly.sh" GET "$url$path" "${status:-200}" || wrong=1
    checked=$((checked + 1))
  done <"$list"
  [ "$checked" -gt 0 ] && [ "$wrong" -eq 0 ]
}

lane_smoke() {
  [ -n "${K6_IMAGE:-}" ] && [ -r "$root/deploy/chart/files/gate.js" ] || return 1
  "$docker" run --rm --network host -v "$root/deploy/chart/files:/scripts:ro" \
    -e BASE_URL="$url" -e WRITES="$writes" -e MAX_P95_MS="${MAX_P95_MS:-1000}" \
    "$K6_IMAGE" run --no-usage-report /scripts/gate.js
}

lane_schemathesis() {
  [ -n "${SCHEMATHESIS_IMAGE:-}" ] && [ -n "${SCHEMATHESIS_FLAGS:-}" ] || return 1
  # The coverage phase also tries methods that an operation does not declare, so including GET is not
  # enough: every other method is excluded.
  only=
  if [ "$writes" = false ]; then
    for method in POST PUT PATCH DELETE OPTIONS TRACE QUERY; do
      only="$only --exclude-method=$method"
    done
  fi
  # shellcheck disable=SC2086 # the flags of the gate and the exclusions are lists of words
  "$docker" run --rm --network host -v "$root/.github/openapi-spec:/data:ro" "$SCHEMATHESIS_IMAGE" \
    run /data/spec.yaml --url "$url" $SCHEMATHESIS_FLAGS $only
}

failed=
for lane in read smoke schemathesis; do
  echo "verify: lane $lane"
  "lane_$lane" || failed="$failed $lane"
done
if [ -n "$failed" ]; then
  echo "verify: failed lanes:$failed" >&2
  exit 1
fi
echo "verify: every lane passed"
