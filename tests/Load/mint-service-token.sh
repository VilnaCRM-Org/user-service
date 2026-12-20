#!/usr/bin/env bash
# Print a service access token (role ROLE_SERVICE) for the load scenarios that seed accounts through the batch endpoint.
#
# Usage: token="$(mint-service-token.sh)"
# Reads: serviceToken (printed as it is when set), LOAD_TEST_PROJECT (the isolated environment; required when
#   serviceToken is not set), API_HOST and API_PORT (default localhost and LOAD_TEST_APP_PORT, else 18081), and
#   LOAD_TEST_CLIENT_ID and LOAD_TEST_CLIENT_SECRET (default the confidential client that the seed-oauth-client
#   service of docker-compose.load_test.override.yml creates).
# The token is issued by the service itself through the client_credentials grant, so it has the stored record that
# the session gate checks on every request; a token signed outside the service is refused.
set -euo pipefail

if [[ -n "${serviceToken:-}" ]]; then
  printf '%s' "${serviceToken}"
  exit 0
fi

if [[ -z "${LOAD_TEST_PROJECT:-}" ]]; then
  echo "mint-service-token.sh: set serviceToken or LOAD_TEST_PROJECT." >&2
  exit 2
fi

host="${API_HOST:-localhost}"
port="${API_PORT:-${LOAD_TEST_APP_PORT:-18081}}"
client_id="${LOAD_TEST_CLIENT_ID:-ID123}"
client_secret="${LOAD_TEST_CLIENT_SECRET:-Secret1}"

if ! answer="$(curl --silent --show-error --fail-with-body --max-time 30 \
  --data-urlencode grant_type=client_credentials \
  --data-urlencode "client_id=${client_id}" \
  --data-urlencode "client_secret=${client_secret}" \
  "http://${host}:${port}/api/oauth/token")"; then
  echo "mint-service-token.sh: the token endpoint of ${host}:${port} refused the client_credentials grant: ${answer:-no answer}" >&2
  exit 1
fi

token="$(printf '%s' "${answer}" | sed -n 's/.*"access_token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')"
if [[ -z "${token}" ]]; then
  echo "mint-service-token.sh: the token endpoint answered without an access token." >&2
  exit 1
fi
printf '%s' "${token}"
