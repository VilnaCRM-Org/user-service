#!/usr/bin/env bash
# The template runs on no AWS service: fail when an AWS SDK crate or a reference to the removed queue comes back.
#
# Usage: check-no-aws.sh [--root <dir>] [--metadata <file>]
# --root is the repository to check (default: the current directory); --metadata reads the output of
# `cargo metadata` from a file instead of running cargo (used by the tests).
# Exit status: 0 nothing found; 1 at least one finding, one line each on standard error; 2 the check could not run.
set -euo pipefail

fail() {
  echo "check-no-aws.sh: $1" >&2
  exit 2
}

root=.
metadata=
while [ $# -gt 0 ]; do
  case $1 in
    --root) root=${2:?--root needs a directory} ;;
    --metadata) metadata=${2:?--metadata needs a file} ;;
    *) fail "unknown argument: $1" ;;
  esac
  shift 2
done

git -C "$root" rev-parse --git-dir >/dev/null 2>&1 || fail "$root is not a git repository"

if [ -n "$metadata" ]; then
  packages=$(cat -- "$metadata") || fail "cannot read $metadata"
else
  packages=$(cd "$root" && cargo metadata --locked --format-version 1) || fail "cargo metadata failed"
fi

found=0

# A package object of `cargo metadata` starts with its name and version; dependency and target objects do not.
# The prefixes leave out `aws-lc-*`, the cryptography library of the TLS stack.
crates=$(grep -oE '\{"name":"(aws-config|aws-sdk-[^"]*|aws-smithy-[^"]*)","version":"' <<<"$packages" |
  cut -d '"' -f 4 | sort -u) || true
for crate in $crates; do
  echo "Cargo.lock: the AWS crate $crate is a dependency" >&2
  found=1
done

# Paths that may still name what was removed: the legacy load-test runner, records, the migration guide and the
# tests of this gate.
# The five named Bats files are protected and still hold the old expectations; drop them here once they are updated.
status=0
git -C "$root" grep -nIE 'SQS|sqs_client|SqsSettings|LocalStack|AWS_REGION' -- . \
  ':(exclude)tests/Load' \
  ':(exclude)docs/load-testing.md' \
  ':(exclude)docs/make-targets.md' \
  ':(exclude)docs/adr' \
  ':(exclude)docs/new-service.md' \
  ':(exclude)specs' \
  ':(exclude)CHANGELOG.md' \
  ':(exclude).github/AUTORELEASE.md' \
  ':(exclude)scripts/check-no-aws.sh' \
  ':(exclude)tests/CLI/bats/check_no_aws.bats' \
  ':(exclude)tests/CLI/bats/fixtures' \
  ':(exclude)tests/CLI/bats/make_execution_mode.bats' \
  ':(exclude)tests/CLI/bats/make_general.bats' \
  ':(exclude)tests/CLI/bats/make_lifecycle.bats' \
  ':(exclude)tests/CLI/bats/make_load_tests.bats' \
  ':(exclude)tests/CLI/bats/make_security.bats' \
  ':(exclude)tests/CLI/bats/test_helper.bash' >&2 || status=$?
case $status in
  0) found=1 ;;
  1) ;;
  *) fail "git grep failed" ;;
esac

exit "$found"
