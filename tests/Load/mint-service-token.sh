#!/usr/bin/env bash
# Print a service JWT (role ROLE_SERVICE) for the load scenarios that seed accounts through the batch endpoint.
#
# Usage: token="$(mint-service-token.sh)"
# Reads: serviceToken (printed as it is when set), LOAD_TEST_PROJECT (the isolated environment whose volume
#   `<project>_load_test_keys` holds the signing key; required when serviceToken is not set).
# The token is signed inside the pinned openssl image of docker-compose.load_test.override.yml by
# generate-service-token.sh, so the private key never leaves the volume.
set -euo pipefail

LOAD_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${LOAD_DIR}/../.." && pwd)"

if [[ -n "${serviceToken:-}" ]]; then
  printf '%s' "${serviceToken}"
  exit 0
fi

if [[ -z "${LOAD_TEST_PROJECT:-}" ]]; then
  echo "mint-service-token.sh: set serviceToken or LOAD_TEST_PROJECT." >&2
  exit 2
fi

openssl_image="$(sed -n 's/^ *image: \(mirror.gcr.io\/alpine\/openssl:[^ ]*\).*/\1/p' "${REPO_ROOT}/docker-compose.load_test.override.yml" | head -n 1)"
if [[ -z "${openssl_image}" ]]; then
  echo "mint-service-token.sh: no openssl image found in docker-compose.load_test.override.yml." >&2
  exit 1
fi

docker run --rm -v "${LOAD_TEST_PROJECT}_load_test_keys:/secrets:ro" \
  -v "${LOAD_DIR}/generate-service-token.sh:/generate.sh:ro" --entrypoint sh "${openssl_image}" /generate.sh
