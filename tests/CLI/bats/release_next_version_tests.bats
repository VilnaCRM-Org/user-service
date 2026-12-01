#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

SCRIPT="${BATS_TEST_DIRNAME}/../../../scripts/release-next-version.sh"

setup() {
  REPO="$(mktemp -d)"
  cd "$REPO"
  git init -q -b main
  git config user.email "test@example.com"
  git config user.name "Test"
  git config commit.gpgsign false
}

teardown() {
  cd "$BATS_TEST_DIRNAME"
  rm -rf "$REPO"
}

commit() {
  git commit -q --allow-empty -m "$1"
}

@test "feat commit bumps the minor version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "feat(#1): add thing"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v1.3.0\nprevious=v1.2.3'
}

@test "fix commit bumps the patch version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "fix(#2): repair thing"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v1.2.4\nprevious=v1.2.3'
}

@test "perf commit bumps the patch version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "perf: speed up thing"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v1.2.4\nprevious=v1.2.3'
}

@test "feat with bang bumps the major version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "feat(api)!: drop endpoint"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v2.0.0\nprevious=v1.2.3'
}

@test "BREAKING CHANGE footer bumps the major version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "fix: change behaviour

BREAKING CHANGE: responses differ"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v2.0.0\nprevious=v1.2.3'
}

@test "BREAKING-CHANGE footer bumps the major version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "refactor: rework

BREAKING-CHANGE: config renamed"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v2.0.0\nprevious=v1.2.3'
}

@test "major wins over minor and patch" {
  commit "chore: initial"
  git tag v1.2.3
  commit "fix: a"
  commit "feat: b"
  commit "feat!: c"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v2.0.0\nprevious=v1.2.3'
}

@test "only chore and docs commits print nothing" {
  commit "chore: initial"
  git tag v1.2.3
  commit "chore(deps): bump"
  commit "docs: update readme"

  run bash "$SCRIPT"

  assert_success
  assert_output ""
}

@test "highest semver tag wins over a more recent lower tag" {
  commit "chore: initial"
  git tag v2.8.0
  commit "chore: middle"
  git tag v0.8.0
  commit "feat: add thing"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v2.9.0\nprevious=v2.8.0'
}

@test "non semver tags are ignored" {
  commit "chore: initial"
  git tag v1.0.0
  commit "chore: next"
  git tag v9.9.9-rc1
  git tag vnext
  commit "fix: bug"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v1.0.1\nprevious=v1.0.0'
}

@test "orphan tag is used as previous and the range starts at the merge base" {
  commit "chore: initial"
  git tag v1.0.0
  commit "feat: already released on main"
  git checkout -q -b orphan
  commit "chore: release commit"
  git tag v1.1.0
  git checkout -q main
  commit "fix: after the orphan"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v1.1.1\nprevious=v1.1.0'
}

@test "commits before the merge base of an orphan tag are not counted" {
  commit "chore: initial"
  commit "feat: old feature"
  git checkout -q -b orphan
  commit "chore: release commit"
  git tag v1.1.0
  git checkout -q main
  commit "docs: after the orphan"

  run bash "$SCRIPT"

  assert_success
  assert_output ""
}

@test "no tags bases the version on 0.0.0" {
  commit "chore: initial"
  commit "feat: first feature"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v0.1.0\nprevious=none'
}

@test "an older feat below a newer chore still bumps the minor version" {
  commit "chore: initial"
  git tag v1.2.3
  commit "feat(#1): add thing"
  commit "fix(#2): repair thing"
  commit "chore(#3): tidy up"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v1.3.0\nprevious=v1.2.3'
}

@test "a tag with no common ancestor counts every commit on HEAD" {
  commit "chore: initial"
  git checkout -q --orphan other
  commit "chore: unrelated root"
  git tag v3.0.0
  git checkout -q main
  commit "fix(#4): repair thing"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v3.0.1\nprevious=v3.0.0'
}

@test "tags with leading zeros are not semver and are ignored" {
  commit "chore: initial"
  git tag v1.2.08
  commit "fix(#5): repair thing"

  run bash "$SCRIPT"

  assert_success
  assert_output $'next=v0.0.1\nprevious=none'
}
