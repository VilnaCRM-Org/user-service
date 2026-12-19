#!/usr/bin/env bash
# Seed the accounts of the Schemathesis run, then run the command that follows `--`.
#
# Usage: schemathesis-seed.sh -- <command...>   (inside scripts/with-load-test-stack.sh)
# Builds the fixtures image (Dockerfile target `fixtures`: the binary with the `test-fixtures` feature) when
# $FIXTURES_IMAGE (default <directory name>-fixtures:test) is not present, runs `seed-schemathesis` (the accounts) and `seed-oauth-client`
# (the client of the snapshot's examples) once in the isolated project $LOAD_TEST_PROJECT, mints a service token (ROLE_SERVICE) from the keys of that project, exports it as
# SCHEMATHESIS_SERVICE_TOKEN and runs the command. The service under test is not touched: it is still the production
# image, and the fixtures image is used for the one seed command only.
# Exit status: the command's; 2 for a usage error; 1 when the seed or the token fails.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

[ "${1-}" = "--" ] && [ "$#" -ge 2 ] || { echo "Usage: schemathesis-seed.sh -- <command...>" >&2; exit 2; }
shift
[ -n "${LOAD_TEST_PROJECT-}" ] || { echo "schemathesis-seed.sh: LOAD_TEST_PROJECT is not set; run it through scripts/with-load-test-stack.sh" >&2; exit 2; }

default_project="$(basename "$ROOT" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9_\n-' '-')"
export FIXTURES_IMAGE="${FIXTURES_IMAGE:-${default_project}-fixtures:test}"

if ! "${DOCKER:-docker}" image inspect "$FIXTURES_IMAGE" >/dev/null 2>&1; then
  "${DOCKER:-docker}" build --target fixtures --tag "$FIXTURES_IMAGE" .
fi

for seed in seed-schemathesis seed-authorize-client; do
  docker compose -p "$LOAD_TEST_PROJECT" -f docker-compose.yml -f docker-compose.load_test.override.yml \
    -f docker-compose.schemathesis.yml run --rm --no-deps "$seed" || {
    echo "schemathesis-seed.sh: ${seed} failed" >&2
    exit 1
  }
done

SCHEMATHESIS_SERVICE_TOKEN="$(tests/Load/mint-service-token.sh)" || {
  echo "schemathesis-seed.sh: no service token could be minted" >&2
  exit 1
}
export SCHEMATHESIS_SERVICE_TOKEN

exec "$@"
