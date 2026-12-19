#!/usr/bin/env bash
# Seed the accounts of the Schemathesis run, then run the command that follows `--`.
#
# Usage: schemathesis-seed.sh -- <command...>   (inside scripts/with-load-test-stack.sh)
# Runs the two seed services of docker-compose.schemathesis.yml once in the isolated project $LOAD_TEST_PROJECT:
# `seed-schemathesis` (the accounts) and `seed-authorize-client` (the client of the snapshot's examples). Compose builds
# their image on every run (`--build`, so that it always matches the tree) from the Dockerfile target `fixtures` (the binary with the `test-fixtures` feature). The
# script then mints a service token (ROLE_SERVICE) from the keys of that project, exports it as
# SCHEMATHESIS_SERVICE_TOKEN and runs the command. The service under test is not touched: it is still the production
# image, and the fixtures image is used for the seed commands only.
# Exit status: the command's; 2 for a usage error; 1 when the seed or the token fails.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

[ "${1-}" = "--" ] && [ "$#" -ge 2 ] || { echo "Usage: schemathesis-seed.sh -- <command...>" >&2; exit 2; }
shift
[ -n "${LOAD_TEST_PROJECT-}" ] || { echo "schemathesis-seed.sh: LOAD_TEST_PROJECT is not set; run it through scripts/with-load-test-stack.sh" >&2; exit 2; }

for seed in seed-schemathesis seed-authorize-client; do
  docker compose -p "$LOAD_TEST_PROJECT" -f docker-compose.yml -f docker-compose.load_test.override.yml \
    -f docker-compose.schemathesis.yml run --build --rm --no-deps "$seed" || {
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
