#!/usr/bin/env bash
# Runs one suite of the deployed site from outside (S14.14); called by the test-deployed-* targets of make/service.mk.
#
# Usage: deployed-suite.sh smoke|schemathesis [--prod-safe]
# Reads from the environment: SITE_URL (required, an https address without a path), ALLOW_HTTP (1 admits http, for a local
# service), and the images K6_IMAGE and SCHEMATHESIS_IMAGE. The address is never pasted into a command text.
# Exit status: the one of the suite; 2 for a usage error or an address that is refused.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."

usage() {
  echo 'usage: deployed-suite.sh smoke|schemathesis [--prod-safe]' >&2
  exit 2
}

suite=${1-} read_only=''
case "${2-}" in
  '') ;;
  --prod-safe) read_only=1 ;;
  *) usage ;;
esac

site=${SITE_URL-}
scheme=https
[ "${ALLOW_HTTP-}" = 1 ] && scheme='https?'
if [[ ! "$site" =~ ^${scheme}://[A-Za-z0-9.-]+(:[0-9]+)?/?$ ]]; then
  echo 'deployed-suite.sh: SITE_URL must be an https address without a path, for example https://api.vilnacrmtest.com' >&2
  exit 2
fi
site=${site%/}

case "$suite" in
  smoke)
    exec docker run --rm --network host -v "$PWD/tests/deployed-smoke:/scripts:ro" \
      -e BASE_URL="$site" -e ALLOW_HTTP="${ALLOW_HTTP-}" -e READ_ONLY="$read_only" "${K6_IMAGE:?}" run /scripts/public.js
    ;;
  schemathesis)
    # The operations and checks of the gate Job (gate.lanes.schemathesis of the chart), slower than the limit of 100
    # anonymous requests a minute. In production no operation that starts a sign-in or an authorization.
    options=(--include-method=GET --max-examples=20 "--checks=not_a_server_error,status_code_conformance" --rate-limit=80/m)
    [ -z "$read_only" ] || options+=('--exclude-path-regex=^/api/(auth/social|oauth/authorize)')
    exec docker run --rm --network host -v "$PWD/.github/openapi-spec:/data:ro" \
      "${SCHEMATHESIS_IMAGE:?}" run /data/spec.yaml --url "$site" "${options[@]}"
    ;;
  *) usage ;;
esac
