#!/usr/bin/env bash
# Restart the service of the isolated environment while the sign-in flow runs against it, and fail when a request
# that the service accepted gets no answer (tests/Load/soak/restartUnderLoad.js counts them as `lost_requests`).
#
# Usage: run-restart-under-load.sh
# Reads: LOAD_TEST_PROJECT, RESTART_COMMAND (default: restart the `app` service of the isolated project), SOAK_DURATION
#   (seconds of load, default 40), RESTART_AFTER (seconds before the restart, default 15), and what run-soak-flow.sh reads.
# Exit status: the status of the K6 run: 0 when no request was lost.
set -euo pipefail

LOAD_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${LOAD_DIR}/../.." && pwd)"
project="${LOAD_TEST_PROJECT:-}"
duration="${SOAK_DURATION:-40}"
restart_after="${RESTART_AFTER:-15}"

default_restart() {
  docker compose -p "${project}" -f "${REPO_ROOT}/docker-compose.yml" -f "${REPO_ROOT}/docker-compose.load_test.override.yml" \
    restart --timeout 15 app
}

if [[ -z "${RESTART_COMMAND:-}" && -z "${project}" ]]; then
  echo "run-restart-under-load.sh: set LOAD_TEST_PROJECT or RESTART_COMMAND." >&2
  exit 2
fi

export SOAK_DURATION="${duration}"
export SOAK_RPS="${SOAK_RPS:-10}"
(
  sleep "${restart_after}"
  echo "restarting the service"
  if [[ -n "${RESTART_COMMAND:-}" ]]; then bash -c "${RESTART_COMMAND}"; else default_restart; fi
  echo "the service is back"
) &
restarter=$!

status=0
"${LOAD_DIR}/run-soak-flow.sh" restartUnderLoad || status=$?
wait "${restarter}" || status=$?
exit "${status}"
