#!/usr/bin/env bash
# Start (up) or remove (down) the QA stack: the load-test compose project plus tests/qa/docker-compose.qa.yml.
# Usage: tests/qa/run-stack.sh up|down|logs [service...]
# Reads QA_PROJECT (default user-service-qa), APP_IMAGE (default user-service-app:prod), LOAD_TEST_APP_PORT (18081),
# LOAD_TEST_MAILPIT_PORT (18025) and QA_APP_RL_PORT (18082). The image must already exist (docker build or tests/qa/package-image.sh).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
export QA_PROJECT="${QA_PROJECT:-user-service-qa}"
export APP_IMAGE="${APP_IMAGE:-user-service-app:prod}"
compose() {
  docker compose -p "$QA_PROJECT" -f docker-compose.yml -f docker-compose.load_test.override.yml -f tests/qa/docker-compose.qa.yml "$@"
}
case "${1:-}" in
  up)
    compose up --detach --wait --wait-timeout 180 --no-build
    # the migrate service of the stack has already created the schema
    ;;
  down) compose down --volumes --remove-orphans ;;
  logs) shift; compose logs --no-color "$@" ;;
  *) echo "usage: run-stack.sh up|down|logs" >&2; exit 2 ;;
esac
