#!/usr/bin/env bats
# bats file_tags=repository
# Rule (a) of scripts/check-invariants.sh for a job that calls a reusable workflow: GitHub refuses
# timeout-minutes there, so only a call of an organisation workflow at a commit needs none. Each case
# edits a clone of the repository, so the tree under check is the real one.

load test_helper

setup() {
  _common_setup
  tree="${BATS_TEST_TMPDIR}/tree"
  git clone --quiet --local --no-hardlinks "${REPO_ROOT}" "${tree}"
  publish="${tree}/.github/workflows/publish.yml"
}

teardown() {
  restore_planted
}

# Replaces the reference of the publish call and fails when nothing changed.
call() {
  sed -i.bak "s|^    uses: VilnaCRM-Org/bootstrap-infrastructure/.*|    uses: $1|" "${publish}"
  rm -f -- "${publish}.bak"
  grep -qxF -- "    uses: $1" "${publish}"
}

check() {
  run "${REPO_ROOT}/scripts/check-invariants.sh" --root "${tree}"
}

@test "(a) a call of an organisation workflow at a commit needs no timeout" {
  check
  assert_success
}

@test "(a) a call of another repository's workflow still needs a timeout" {
  call "other/repository/.github/workflows/publish.yml@$(printf 'b%.0s' {1..40})"
  check
  assert_failure 1
  assert_line --regexp '^\(a\) .*job release has no timeout-minutes'
}

@test "(a) a call of an organisation workflow at a branch still needs a timeout" {
  call 'VilnaCRM-Org/bootstrap-infrastructure/.github/workflows/service-publish.yml@main'
  check
  assert_failure 1
  assert_line --regexp '^\(a\) .*job release has no timeout-minutes'
}
