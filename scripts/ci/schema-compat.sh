#!/usr/bin/env bash
# Prove that schema N works with code N-1 (FR-9): the integration tests of the merge base run against the
# migrations of the working tree.
#
# Usage: schema-compat.sh [BASE_REF]
# BASE_REF defaults to origin/main. The commit under test is the merge base of HEAD and BASE_REF, the code that
# is still deployed while the new migrations run (expand, then deploy, then contract).
#
# The migrations of a binary are embedded when it is compiled (`sqlx::migrate!`), so the merge base is checked out in
# a temporary worktree, its `migrations/` is replaced by the one of the working tree and the integration tests are
# built and run there: every `#[sqlx::test(migrator = "MIGRATOR")]` of the old code then creates its database from the
# new schema. SQLX_OFFLINE is set, so the queries of the old code are checked against its own `.sqlx` files when it
# compiles and against the new schema when the tests run.
#
# Environment:
#   SCHEMA_COMPAT_TEST_CMD   The test command, run inside the worktree (default: the command of
#                            `make integration-tests`, which `make schema-compat` passes in).
#   SCHEMA_COMPAT_EXCLUDE    A nextest filter expression of the tests to leave out, in place of EXCLUDED below.
#   SCHEMA_COMPAT_WORKTREE   Where the merge base is checked out (default: target/schema-compat/base, which is removed
#                            at the end; its build output stays in CARGO_TARGET_DIR).
#   CARGO_TARGET_DIR         Where the old code is built (default: target/ of this checkout, so that the compiled
#                            dependencies are shared).
#
# Exit status: 0 when the migrations do not differ from the merge base ("nothing to check") or the old tests pass,
# 1 when an old test fails against the new schema (status 100 of nextest), 2 when there is no verdict: the base
# cannot be read, the worktree cannot be made, or the old code does not build or its test command does not run.
set -euo pipefail

base_ref="${1:-origin/main}"
root="$(git rev-parse --show-toplevel)"
cd "$root"

# Tests of the merge base that are left out, each with its reason. None asserts the exact schema or set of
# migrations of its own tree: `migrate.rs` counts the migrations that the binary embeds, and the schema
# conventions are checked for every table whatever the set is.
# - package(xtask): the tests of the repository tooling open no database, and the ones that run cargo on a whole
#   workspace pass nextest's time limit in a fresh worktree.
EXCLUDED='package(xtask)'

if ! merge_base="$(git merge-base HEAD "$base_ref" 2>/dev/null)"; then
  echo "schema-compat: cannot find the merge base of HEAD and ${base_ref}; fetch it (a shallow clone needs fetch-depth: 0)" >&2
  exit 2
fi

# A fixed place keeps the compiled workspace crates of the old code (the path is part of their identity) between runs.
worktree="${SCHEMA_COMPAT_WORKTREE:-$root/target/schema-compat/base}"
cleanup() {
  cd "$root"
  git worktree remove --force "$worktree" >/dev/null 2>&1 || true
  rm -rf "$worktree"
}
cleanup
trap cleanup EXIT

if ! { mkdir -p "$(dirname "$worktree")" &&
  git worktree add --quiet --detach "$worktree" "$merge_base" &&
  rm -rf "${worktree:?}/migrations" &&
  cp -R "$root/migrations" "$worktree/migrations"; }; then
  echo "schema-compat: cannot check out ${merge_base:0:12} in ${worktree}" >&2
  exit 2
fi

if [ -z "$(git -C "$worktree" status --porcelain --untracked-files=all -- migrations)" ]; then
  echo "schema-compat: migrations/ does not differ from the merge base ${merge_base:0:12}; nothing to check"
  exit 0
fi

echo "schema-compat: running the integration tests of ${merge_base:0:12} against the migrations of the working tree"
git -C "$worktree" status --short -- migrations

filter="${SCHEMA_COMPAT_EXCLUDE:-$EXCLUDED}"
test_cmd="${SCHEMA_COMPAT_TEST_CMD:-cargo nextest run --locked --workspace --test integration --features service/test-fixtures}"

cd "$worktree"
export SQLX_OFFLINE=true
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
# shellcheck disable=SC2086 # the command is a list of words
if env -u DATABASE_URL scripts/with-env.sh .env .env.test -- $test_cmd -E "not ($filter)"; then
  echo "schema-compat: the code of the merge base runs on the new schema"
else
  status=$?
  if [ "$status" -eq 100 ]; then
    echo "schema-compat: tests of the merge base fail on the new schema; the migration is not expand-only" >&2
    exit 1
  fi
  echo "schema-compat: the tests of the merge base did not run (status ${status}); this says nothing about the migration" >&2
  exit 2
fi
