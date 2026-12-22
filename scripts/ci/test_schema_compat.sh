#!/usr/bin/env bash
# Self-test of schema-compat.sh in scratch git repositories, with a test command that stands in for the integration
# tests: the gate must say "nothing to check" when the migrations do not differ, run the tests of the merge base on
# the migrations of the working tree when they do, fail when those tests fail, and refuse a base it cannot read.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/schema-compat.sh"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.test GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.test

fail() {
  echo "test_schema_compat: $1" >&2
  exit 1
}

# A repository whose with-env.sh only runs the command, as the real one does after it has read the env files.
new_repo() {
  local dir="$scratch/$1"
  mkdir -p "$dir/scripts" "$dir/migrations"
  git -C "$dir" init --quiet --initial-branch=main
  # shellcheck disable=SC2016 # the variables belong to the script that is written, not to this one
  printf '#!/bin/sh\nwhile [ "$1" != -- ]; do shift; done\nshift\nexec "$@"\n' >"$dir/scripts/with-env.sh"
  chmod +x "$dir/scripts/with-env.sh"
  : >"$dir/.env"
  : >"$dir/.env.test"
  echo 'CREATE TABLE a (id int);' >"$dir/migrations/1_a.up.sql"
  git -C "$dir" add -A
  git -C "$dir" commit --quiet -m base
  echo "$dir"
}

# The stand-in test command: it evaluates $STUB inside the worktree; its arguments are the filter that the gate
# appends.
# shellcheck disable=SC2016 # the variables belong to the script that is written, not to this one
printf '#!/bin/sh\neval "$STUB"\n' >"$scratch/stub.sh"
chmod +x "$scratch/stub.sh"

# run <repo> <shell command of the stand-in> [base]: the output goes to $scratch/out, the status is returned.
run() {
  (cd "$1" && STUB="$2" SCHEMA_COMPAT_WORKTREE="$scratch/worktree" SCHEMA_COMPAT_TEST_CMD="$scratch/stub.sh" "$script" "${3:-main}") >"$scratch/out" 2>&1
}

# The integration tests of the merge base connect to the secured Valkey servers, so the target starts them.
plan="$(make -C "$(dirname "$script")/../.." --no-print-directory -n schema-compat IN_DEV_CONTAINER=0)"
grep -qF 'valkey-acl valkey-certs valkey-tls' <<<"$plan" || fail "make schema-compat must start the secured Valkey servers"

repo="$(new_repo same)"
run "$repo" 'false' || fail "an unchanged migrations directory must not run the tests: $(cat "$scratch/out")"
grep -q 'nothing to check' "$scratch/out" || fail "an unchanged migrations directory must say so"

repo="$(new_repo added)"
echo 'ALTER TABLE a ADD COLUMN b int;' >"$repo/migrations/2_b.up.sql"
run "$repo" 'test -f migrations/2_b.up.sql' || fail "the old tests must see the new migration: $(cat "$scratch/out")"
grep -q 'runs on the new schema' "$scratch/out" || fail "a passing run must say so"

# The tooling tests open no database, so the default filter leaves them out.
run "$repo" 'echo "filter: $*"' || fail "the filter must be passed on: $(cat "$scratch/out")"
grep -qF 'filter: -E not (package(xtask))' "$scratch/out" || fail "the xtask tests must be left out: $(cat "$scratch/out")"

repo="$(new_repo edited)"
echo 'ALTER TABLE a RENAME COLUMN id TO key;' >"$repo/migrations/1_a.up.sql"
run "$repo" 'grep -q RENAME migrations/1_a.up.sql' || fail "the old tests must see an edited migration: $(cat "$scratch/out")"

repo="$(new_repo breaking)"
echo 'ALTER TABLE a RENAME COLUMN id TO key;' >"$repo/migrations/2_rename.up.sql"
# nextest exits with 100 for a failed test and with another status for a build or a setup that failed.
status=0
run "$repo" 'exit 100' || status=$?
[ "$status" -eq 1 ] || fail "a failing old test must exit with 1, got ${status}"
grep -q 'not expand-only' "$scratch/out" || fail "a failure must name the cause"

status=0
run "$repo" 'exit 101' || status=$?
[ "$status" -eq 2 ] || fail "old code that cannot be built must exit with 2, got ${status}"
if grep -q 'not expand-only' "$scratch/out"; then fail "a broken build is not a verdict on the migration"; fi

repo="$(new_repo unreadable)"
echo 'SELECT 1;' >"$repo/migrations/2_x.up.sql"
status=0
run "$repo" 'true' no-such-ref || status=$?
[ "$status" -eq 2 ] || fail "an unknown base must exit with 2, got ${status}"

status=0
SCHEMA_COMPAT_WORKTREE_PARENT="$scratch/not-a-directory"
: >"$SCHEMA_COMPAT_WORKTREE_PARENT"
repo="$(new_repo blocked)"
echo 'SELECT 1;' >"$repo/migrations/2_x.up.sql"
(cd "$repo" && SCHEMA_COMPAT_WORKTREE="$SCHEMA_COMPAT_WORKTREE_PARENT/worktree" "$script" main) >"$scratch/out" 2>&1 || status=$?
[ "$status" -eq 2 ] || fail "a worktree that cannot be built must exit with 2, got ${status}"

echo 'test_schema_compat: the gate passes, fails and skips as it must'
