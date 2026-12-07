#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Supply-chain pinning gate (#452): scripts/workflow-lint/check-pinning.py fails on any unpinned
# `uses:`, image or default-branch clone. Each test builds a throw-away repository tree.

SHA="34e114876b0b11c390a56381ad16ebd13914f8d5"
DIGEST="sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

setup() {
  checker="$BATS_TEST_DIRNAME/../../../scripts/workflow-lint/check-pinning.py"
  tree="$BATS_TEST_TMPDIR/repo"
  mkdir -p "$tree/.github/workflows"
  write_pinned_tree
}

write_workflow() {
  printf 'name: t\non: push\njobs:\n  j:\n    runs-on: ubuntu-latest\n    steps:\n%s\n' "$1" > "$tree/.github/workflows/t.yml"
}

write_pinned_tree() {
  write_workflow "      - uses: actions/checkout@${SHA} # v4.4.0
      - uses: ./local-action
      - uses: docker://openapitools/openapi-diff@${DIGEST}
      - run: git clone --depth 1 --branch v1.0.0 https://example.com/x.git"
  printf 'services:\n  a:\n    image: ${A_IMAGE:-redis:8.0.0-alpine@%s}\n  b:\n    image: mongo:8.0.38@%s\n' "$DIGEST" "$DIGEST" > "$tree/docker-compose.yml"
  printf 'FROM php:8.4@%s AS base\nFROM base AS dev\nFROM scratch\n' "$DIGEST" > "$tree/Dockerfile"
  printf 'SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5@%s\n' "$DIGEST" > "$tree/Makefile"
}

@test "the repository itself has no pinning finding" {
  run python3 "$checker" "$BATS_TEST_DIRNAME/../../.."
  assert_success
  assert_output --partial "0 finding(s)"
}

@test "an all-pinned tree passes" {
  run python3 "$checker" "$tree"
  assert_success
  assert_output --partial "0 finding(s)"
}

@test "a seeded actions/checkout@v4 fails" {
  write_workflow "      - uses: actions/checkout@v4"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "::error file=.github/workflows/t.yml,line=7::"
  assert_output --partial "full-length commit SHA"
}

@test "a SHA without a version comment fails" {
  write_workflow "      - uses: actions/checkout@${SHA}"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "needs a version comment"
}

@test "a SHA with a non-version comment fails" {
  write_workflow "      - uses: actions/checkout@${SHA} # trust me"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "needs a version comment"
}

@test "a third-party action pinned by tag fails" {
  write_workflow "      - uses: someowner/someaction@v1"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "full-length commit SHA"
}

@test "a docker:// action without a digest fails" {
  write_workflow "      - uses: docker://alpine:3.20"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "@sha256"
}

@test "a compose image without a digest fails" {
  printf 'services:\n  a:\n    image: redis:8.0.0-alpine\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=docker-compose.yml,line=3"
}

@test "an unpinned default of a variable-driven compose image fails" {
  printf 'services:\n  a:\n    image: ${A_IMAGE:-mongo:${V:-8.0}}\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "not pinned by digest"
}

@test "a :latest image fails even with a digest" {
  printf 'services:\n  a:\n    image: redis:latest@%s\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "not ':latest'"
}

@test "a :latest image without a digest fails" {
  printf 'services:\n  a:\n    image: redis:latest\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
}

@test "a Dockerfile FROM without a digest fails" {
  printf 'FROM php:8.4-alpine AS base\n' > "$tree/Dockerfile"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=Dockerfile,line=1"
}

@test "a stage-name FROM passes" {
  printf 'FROM php:8.4@%s AS frankenphp_base\nFROM frankenphp_base AS x\n' "$DIGEST" > "$tree/Dockerfile"
  run python3 "$checker" "$tree"
  assert_success
}

@test "an unpinned SCHEMATHESIS_IMAGE default fails in the Makefile and in a script" {
  printf 'SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5\n' > "$tree/Makefile"
  run python3 "$checker" "$tree"
  assert_failure
  mkdir "$tree/scripts"
  printf 'SCHEMATHESIS_IMAGE=${SCHEMATHESIS_IMAGE:-schemathesis/schemathesis:4.9.5}\n' > "$tree/scripts/run.sh"
  printf 'SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5@%s\n' "$DIGEST" > "$tree/Makefile"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=scripts/run.sh,line=1"
}

@test "a :latest image in a script fails" {
  mkdir "$tree/scripts"
  printf 'docker run --rm openapitools/openapi-diff:latest a b\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "floating image reference"
}

@test "a git clone without --branch fails" {
  write_workflow "      - run: git clone --depth 1 https://example.com/x.git"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "git clone without --branch"
}

@test "a git clone with --branch on a continued line passes" {
  write_workflow '      - run: |
          git clone --depth 1 \
            --branch v1.0.0 https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_success
}

@test "actions under .github/actions are checked too" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: composite\n  steps:\n    - uses: actions/cache@v4\n' > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/actions/a/action.yml,line=4"
}

@test "zizmor and actionlint through lint-workflows.sh fail on a seeded unpinned third-party action" {
  write_workflow "      - uses: someowner/someaction@v1"
  sed -i 's/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    timeout-minutes: 5/' "$tree/.github/workflows/t.yml"
  cd "$tree"
  PINNING_ROOT="$tree" run bash "$BATS_TEST_DIRNAME/../../../scripts/lint-workflows.sh" "$tree/.github/workflows"
  assert_failure
  assert_output --partial "unpinned-uses"
  assert_output --partial "check-pinning"
}
