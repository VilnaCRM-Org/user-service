#!/usr/bin/env bats
# Tests of scripts/check-no-aws.sh (gate G32) on small repositories generated in the test's temporary directory.
# The script is called directly, because Make reports every failed recipe with status 2.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=repository

setup() {
  _common_setup
  script="${REPO_ROOT}/scripts/check-no-aws.sh"
  tree="${BATS_TEST_TMPDIR}/tree"
  metadata="${BATS_TEST_TMPDIR}/metadata.json"
  git init --quiet "${tree}"
  package_metadata serde aws-lc-rs aws-lc-sys
}

teardown() {
  restore_planted
}

# Writes the part of the `cargo metadata` output that the script reads: one package object for each name.
package_metadata() {
  local name packages=''
  for name in "$@"; do
    packages+="{\"name\":\"${name}\",\"version\":\"1.0.0\",\"dependencies\":[{\"name\":\"aws-sdk-optional\",\"source\":null}]},"
  done
  printf '{"packages":[%s]}\n' "${packages%,}" >"${metadata}"
}

# track <path> <line>: writes a file of the tree and adds it to the index.
track() {
  mkdir -p "$(dirname "${tree}/$1")"
  printf '%s\n' "$2" >"${tree}/$1"
  git -C "${tree}" add -- "$1"
}

check() {
  run "${script}" --root "${tree}" --metadata "${metadata}"
}

@test "a tree without an AWS crate or a removed name passes, the cryptography crates and optional dependencies too" {
  track crates/service/src/main.rs 'fn main() {}'
  check
  assert_success
  assert_output ''
}

@test "each removed name is reported with its file and line" {
  local row path text
  for row in 'crates/a.rs|use SQS;' 'crates/b.rs|let c = sqs_client();' 'crates/c.rs|struct SqsSettings;' \
    'docker-compose.yml|image: LocalStack' '.env|AWS_REGION=eu-west-1'; do
    path=${row%%|*}
    text=${row#*|}
    track "${path}" "${text}"
    check
    assert_failure 1
    assert_line "${path}:1:${text}"
    git -C "${tree}" rm --quiet --force -- "${path}"
  done
}

@test "the allowed paths and untracked files are not read" {
  local path
  for path in tests/Load/config.sh docs/load-testing.md docs/adr/0001.md specs/plan.md CHANGELOG.md; do
    track "${path}" 'LocalStack and AWS_REGION'
  done
  printf 'SQS\n' >"${tree}/untracked.txt"
  check
  assert_success
}

@test "an AWS crate in the metadata fails by its prefix, also one that deny.toml does not name" {
  local crate
  for crate in aws-config aws-sdk-sqs aws-smithy-mocks aws-smithy-eventstream; do
    package_metadata serde "${crate}"
    check
    assert_failure 1
    assert_output "Cargo.lock: the AWS crate ${crate} is a dependency"
  done
}

@test "a directory that is not a repository and an unknown argument exit 2" {
  run "${script}" --root "${BATS_TEST_TMPDIR}" --metadata "${metadata}"
  assert_failure 2
  run "${script}" --frobnicate
  assert_failure 2
}

@test "a metadata file that cannot be read exits 2" {
  run "${script}" --root "${tree}" --metadata "${BATS_TEST_TMPDIR}/missing.json"
  assert_failure 2
}
