#!/usr/bin/env bash
# Prove that the application login of the compose database opens its own database and no other.
#
# Usage: check-isolation.sh [--pooler]
# With --pooler the connections go through the PgBouncer of the stack, which passes every database name on, as the
# Pooler of the platform does: the refusal has to come from PostgreSQL. The service `pooler` must run.
# Reads DB_NAME, DB_USER, DB_PASSWORD (defaults of .env). Connects as DB_USER to DB_NAME, which must succeed, and to
# `template1` and `other`, each of which must be refused (`postgres` is open to it, to create databases). Only the databases that exist at initialisation are
# covered, not `${DB_NAME}_test`, which the test login creates later. Runs `psql` in the `database` container of the
# compose project, so the host needs no client.
# Exit status: 0 the isolation holds; 1 a foreign database accepted the login or the own one refused it, or refused it
# for another reason than the missing right to connect; 2 a container is not running or the usage is wrong.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

user=${DB_USER:-app}
password=${DB_PASSWORD:-local-dev-only}
database=${DB_NAME:-app}

compose() { docker compose --profile pooler "$@"; }

host=127.0.0.1 port=5432 needed=(database) way=directly
case "${1-}" in
  '') ;;
  --pooler) host=pooler port=6432 needed=(database pooler) way='through the pooler' ;;
  *) echo "usage: check-isolation.sh [--pooler]" >&2; exit 2 ;;
esac
for service in "${needed[@]}"; do
  [ -n "$(compose ps --status running -q "$service" 2>/dev/null)" ] || {
    echo "check-isolation.sh: the ${service} service is not running (make start-deps DEPS=database)" >&2
    exit 2
  }
done

# Prints what the server answered, so that a refusal for another reason is no proof.
connect() {
  compose exec -T -e PGPASSWORD="$password" database psql -h "$host" -p "$port" -U "$user" -d "$1" -tAc 'SELECT 1' 2>&1
}

answer="$(connect "$database")" || {
  echo "check-isolation.sh: the login '${user}' cannot open its own database '${database}' ${way}: ${answer}" >&2
  exit 1
}
status=0
for foreign in template1 other; do
  if answer="$(connect "$foreign")"; then
    echo "check-isolation.sh: the login '${user}' opened the foreign database '${foreign}' ${way}" >&2
    status=1
  elif [[ "$answer" != *"permission denied for database"* ]]; then
    echo "check-isolation.sh: '${foreign}' was refused for another reason: ${answer}" >&2
    status=1
  fi
done
[ "$status" -eq 0 ] && echo "check-isolation.sh: '${user}' opens '${database}' only (${way})"
exit "$status"
