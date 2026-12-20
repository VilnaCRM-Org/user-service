#!/usr/bin/env bash
# First-start initialisation of the development database, run by the postgres image as the administrator.
#
# Creates two logins. $DB_USER (the application) owns the database $DB_NAME, is no superuser, may create databases and
# may open `postgres` for that (the Bats database tests create a scratch database through it and migrate it as this
# login), but cannot open `template1` or `other`, the databases that exist when the cluster is initialised and are not
# its own: CONNECT is revoked from PUBLIC on `postgres` and `template1`, and the database `other` exists only to prove
# the isolation (scripts/compose/check-isolation.sh). $DB_TEST_USER (the test harness) may create databases, and may
# open `postgres` because `sqlx database reset` and `#[sqlx::test]` drop and create databases through it; .env.test
# points the tests at it, and `${DB_NAME}_test` is created by it. A database that the administrator creates later (the load-test
# environment does) gets the schema grant of template1, so the application login can migrate it.
# Reads DB_USER, DB_PASSWORD, DB_NAME, DB_TEST_USER, DB_TEST_PASSWORD (compose passes them) and POSTGRES_USER.
# Exit status: 0 success; non-zero when a statement fails.
set -euo pipefail

: "${DB_USER:?DB_USER is required}" "${DB_PASSWORD:?DB_PASSWORD is required}" "${DB_NAME:?DB_NAME is required}"
: "${DB_TEST_USER:?DB_TEST_USER is required}" "${DB_TEST_PASSWORD:?DB_TEST_PASSWORD is required}"

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres \
  -v login="$DB_USER" -v secret="$DB_PASSWORD" -v database="$DB_NAME" \
  -v tester="$DB_TEST_USER" -v tester_secret="$DB_TEST_PASSWORD" <<'SQL'
CREATE ROLE :"login" LOGIN CREATEDB PASSWORD :'secret';
CREATE ROLE :"tester" LOGIN CREATEDB PASSWORD :'tester_secret';
ALTER DATABASE :"database" OWNER TO :"login";
REVOKE CONNECT ON DATABASE postgres FROM PUBLIC;
REVOKE CONNECT ON DATABASE template1 FROM PUBLIC;
GRANT CONNECT ON DATABASE postgres TO :"login", :"tester";
CREATE DATABASE other;
REVOKE CONNECT ON DATABASE other FROM PUBLIC;
\connect template1
GRANT ALL ON SCHEMA public TO :"login", :"tester";
-- pg_stat_statements needs the administrator, so the extension is created here and never by a migration (the
-- application login is no superuser). In template1 it reaches every database created later (the test databases, the
-- load-test database); the existing ones get it below.
CREATE EXTENSION IF NOT EXISTS pg_stat_statements;
\connect :"database"
CREATE EXTENSION IF NOT EXISTS pg_stat_statements;
\connect postgres
CREATE EXTENSION IF NOT EXISTS pg_stat_statements;
SQL
