#!/usr/bin/env bash
# Print a service access token (role ROLE_SERVICE, scope users:create) for the load scenarios that seed accounts through the batch endpoint.
#
# Usage: token="$(mint-service-token.sh)"
# Reads: serviceToken (printed as it is when set), LOAD_TEST_PROJECT (the isolated environment; required when
#   serviceToken is not set), API_PORT (the port of the service on localhost; default LOAD_TEST_APP_PORT, else 18081), and
#   LOAD_TEST_CLIENT_ID and LOAD_TEST_CLIENT_SECRET (default the confidential client that the seed-oauth-client
#   service of docker-compose.load_test.override.yml creates), and LOAD_TEST_SERVICE_SCOPE (the scope asked for;
#   default users:create, which POST /api/users/batch needs besides the role; the seeded client lists no scopes, so
#   it may have any known scope).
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

port="${API_PORT:-${LOAD_TEST_APP_PORT:-18081}}"
client_id="${LOAD_TEST_CLIENT_ID:-ID123}"
client_secret="${LOAD_TEST_CLIENT_SECRET:-Secret1}"
scope="${LOAD_TEST_SERVICE_SCOPE:-users:create}"

# The value of a form field, percent-encoded byte by byte (the C locale makes each character one byte of the UTF-8
# text).
form_value() {
  local LC_ALL=C
  local text=$1 encoded='' character index
  for ((index = 0; index < ${#text}; index++)); do
    character="${text:index:1}"
    case "${character}" in
      [A-Za-z0-9._~-]) encoded+="${character}" ;;
      *) printf -v character '%%%02X' "'${character}"; encoded+="${character}" ;;
    esac
  done
  printf '%s' "${encoded}"
}

# The isolated environment publishes the service on the loopback interface only; the form travels on stdin.
if ! answer="$(curl --silent --show-error --fail-with-body --max-time 30 --data @- "http://localhost:${port}/api/oauth/token" <<FORM
grant_type=client_credentials&client_id=$(form_value "${client_id}")&client_secret=$(form_value "${client_secret}")&scope=$(form_value "${scope}")
FORM
)"; then
  echo "mint-service-token.sh: the token endpoint on port ${port} refused the client_credentials grant: ${answer:-no answer}" >&2
  exit 1
fi

token="$(printf '%s' "${answer}" | sed -n 's/.*"access_token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')"
if [[ -z "${token}" ]]; then
  echo "mint-service-token.sh: the token endpoint answered without an access token." >&2
  exit 1
fi
printf '%s' "${token}"
