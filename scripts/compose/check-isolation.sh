#!/usr/bin/env bash
# Prove that the application login of the compose database opens its own database and no other.
#
# Usage: check-isolation.sh
# Reads DB_NAME, DB_USER, DB_PASSWORD (defaults of .env). Connects as DB_USER to DB_NAME, which must succeed, and to
# `template1` and `other`, each of which must be refused (`postgres` is open to it, to create databases). Only the databases that exist at initialisation are
# covered, not `${DB_NAME}_test`, which the test login creates later. Runs `psql` in the `database` container of the
# compose project, so the host needs no client.
# Exit status: 0 the isolation holds; 1 a foreign database accepted the login or the own one refused it; 2 the
# database container is not running.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

user=${DB_USER:-users}
password=${DB_PASSWORD:-local-dev-only}
database=${DB_NAME:-users}

compose() { docker compose "$@"; }

[ -n "$(compose ps --status running -q database 2>/dev/null)" ] || {
  echo "check-isolation.sh: the database service is not running (make start-deps DEPS=database)" >&2
  exit 2
}

connect() {
  compose exec -T -e PGPASSWORD="$password" database psql -h 127.0.0.1 -U "$user" -d "$1" -tAc 'SELECT 1' >/dev/null 2>&1
}

connect "$database" || { echo "check-isolation.sh: the login '${user}' cannot open its own database '${database}'" >&2; exit 1; }
status=0
for foreign in template1 other; do
  if connect "$foreign"; then
    echo "check-isolation.sh: the login '${user}' opened the foreign database '${foreign}'" >&2
    status=1
  fi
done
[ "$status" -eq 0 ] && echo "check-isolation.sh: '${user}' opens '${database}' only"
exit "$status"
