#!/usr/bin/env bash
# Seed the accounts of the Schemathesis run, then run the command that follows `--`.
#
# Usage: schemathesis-seed.sh -- <command...>   (inside scripts/with-load-test-stack.sh)
# Runs the two seed services of docker-compose.schemathesis.yml once in the isolated project $LOAD_TEST_PROJECT:
# `seed-schemathesis` (the accounts) and `seed-authorize-client` (the client of the snapshot's examples). Compose builds
# their image on every run (`--build`, so that it always matches the tree) from the Dockerfile target `fixtures` (the binary
# with the `test-fixtures` feature). With BUILD_IMAGE=0 and FIXTURES_IMAGE set (CI loads the image that one job built
# from the Dockerfile target `fixtures`) nothing is built: a temporary compose override names that image for both services
# and `run` gets no `--build` (compose has no `run --no-build`; without `--build` it uses the named image). The
# script then mints a service token (ROLE_SERVICE with the scope users:create) from the keys of that project, exports it as
# SCHEMATHESIS_SERVICE_TOKEN and runs the command. The service under test is not touched: it is still the production
# image, and the fixtures image is used for the seed commands only.
# Exit status: the command's; 2 for a usage error; 1 when the seed or the token fails.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

[ "${1-}" = "--" ] && [ "$#" -ge 2 ] || { echo "Usage: schemathesis-seed.sh -- <command...>" >&2; exit 2; }
shift
[ -n "${LOAD_TEST_PROJECT-}" ] || { echo "schemathesis-seed.sh: LOAD_TEST_PROJECT is not set; run it through scripts/with-load-test-stack.sh" >&2; exit 2; }

# BUILD_IMAGE=0 with a prebuilt fixtures image: no build, the override names the image. Otherwise: build as before.
build_args=(--build)
override_args=()
if [ "${BUILD_IMAGE-}" = 0 ] && [ -n "${FIXTURES_IMAGE-}" ]; then
  build_args=()
  override="$(mktemp)"
  trap 'rm -f "$override"' EXIT
  printf 'services:\n  seed-schemathesis:\n    image: %s\n  seed-authorize-client:\n    image: %s\n' \
    "$FIXTURES_IMAGE" "$FIXTURES_IMAGE" >"$override"
  override_args=(-f "$override")
fi

for seed in seed-schemathesis seed-authorize-client; do
  docker compose -p "$LOAD_TEST_PROJECT" -f docker-compose.yml -f docker-compose.load_test.override.yml \
    -f docker-compose.schemathesis.yml "${override_args[@]+"${override_args[@]}"}" run "${build_args[@]+"${build_args[@]}"}" --rm --no-deps "$seed" || {
    echo "schemathesis-seed.sh: ${seed} failed" >&2
    exit 1
  }
done

# `exec` below would skip the trap.
trap - EXIT
[ -z "${override-}" ] || rm -f "$override"

SCHEMATHESIS_SERVICE_TOKEN="$(tests/Load/mint-service-token.sh)" || {
  echo "schemathesis-seed.sh: no service token could be minted" >&2
  exit 1
}
export SCHEMATHESIS_SERVICE_TOKEN

exec "$@"
