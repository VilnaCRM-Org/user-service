#!/usr/bin/env bash
# One K6 run of a soak scenario (tests/Load/soak/<scenario>.js), in the pinned K6 image.
#
# Usage: run-soak-flow.sh <scenario>
# Reads: SOAK_DURATION and SOAK_RPS (override the soak profile of config.json.dist), SOAK_USERS (accounts that
#   notificationPublish seeds, default 20), SOAK_BATCH_SIZE (users per request of outboxRelay, default 2; both are
#   lowered on a slow machine), K6_IMAGE (default: the pinned image of make/tool-versions.mk), K6_BIN (a local k6 binary instead of the image), API_HOST (localhost), API_PORT
#   ($LOAD_TEST_APP_PORT), MAILPIT_PORT ($LOAD_TEST_MAILPIT_PORT), serviceToken (a service JWT; minted from the keys
#   of the isolated environment $LOAD_TEST_PROJECT by mint-service-token.sh when absent).
# Exit status: the status of K6: 99 when a threshold was crossed.
set -euo pipefail

LOAD_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${LOAD_DIR}/../.." && pwd)"
scenario="${1:-}"
[[ -n "${scenario}" && -f "${LOAD_DIR}/soak/${scenario}.js" ]] || {
  echo "Usage: run-soak-flow.sh <scenario>  (a script of tests/Load/soak)" >&2
  exit 2
}

serviceToken="$("${LOAD_DIR}/mint-service-token.sh")"
export serviceToken
export MAILPIT_PORT="${MAILPIT_PORT:-${LOAD_TEST_MAILPIT_PORT:-18025}}"
export API_HOST="${API_HOST:-localhost}"
export API_PORT="${API_PORT:-${LOAD_TEST_APP_PORT:-18081}}"

if [[ -n "${K6_BIN:-}" ]]; then
  cd "${LOAD_DIR}"
  exec "${K6_BIN}" run --summary-trend-stats='avg,min,med,max,p(95),p(99)' "soak/${scenario}.js"
fi

k6_image="${K6_IMAGE:-$(sed -n 's/^export K6_IMAGE[[:space:]]*:=[[:space:]]*//p' "${REPO_ROOT}/make/tool-versions.mk" | head -n 1)}"
exec docker run --rm --network host --user "$(id -u):$(id -g)" -v "${LOAD_DIR}:/loadTests" \
  -e API_HOST -e API_PORT -e MAILPIT_PORT -e SOAK_DURATION -e SOAK_RPS -e SOAK_USERS -e SOAK_BATCH_SIZE -e serviceToken \
  "${k6_image}" run --summary-trend-stats='avg,min,med,max,p(95),p(99)' "/loadTests/soak/${scenario}.js"
