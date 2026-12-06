#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Super-Linter must be a blocking, read-only check (#447); the autofix patch is opt-in through the
# `lint-autofix` label and never blocks the pull request. Nothing commits the patch (#450).

LINT=".github/workflows/code-lint-and-prettify.yml"
AUTOFIX=".github/workflows/lint-autofix.yml"

@test "the blocking lint workflow keeps the lint job" {
  run grep -E '^  lint:$' "$LINT"
  assert_success
}

@test "the blocking lint workflow does not continue on error" {
  run grep -n 'continue-on-error' "$LINT"
  assert_failure
}

@test "the blocking lint workflow has no FIX_ option" {
  run grep -n 'FIX_' "$LINT"
  assert_failure
}

@test "the blocking lint workflow lints changed files only" {
  run grep -E '^\s+VALIDATE_ALL_CODEBASE: false$' "$LINT"
  assert_success
}

@test "the blocking lint workflow checks out the default merge commit" {
  run grep -A4 -E 'uses: actions/checkout@' "$LINT"
  assert_success
  refute_output --partial 'ref:'
  run grep -n 'ref:' "$LINT"
  assert_failure
}

@test "the blocking lint workflow uploads no artifacts" {
  run grep -n 'upload-artifact' "$LINT"
  assert_failure
}

@test "the autofix workflow is gated on the lint-autofix label" {
  run grep -F "if: contains(github.event.pull_request.labels.*.name, 'lint-autofix')" "$AUTOFIX"
  assert_success
}

@test "the autofix workflow never blocks the pull request" {
  run grep -E '^\s+continue-on-error: true$' "$AUTOFIX"
  assert_success
}

@test "the autofix workflow uses no secrets" {
  run grep -nE 'secrets[[:space:]]*(\.|\[)' "$AUTOFIX"
  assert_failure
}

@test "the autofix workflow is read-only" {
  run grep -nE '(:[[:space:]]*write([[:space:]]|$)|write-all)' "$AUTOFIX"
  assert_failure
}

@test "no workflow commits the lint patch: the autofix patch is applied by the developer" {
  run grep -rln -e 'workflow_run' -e 'lint-fixes-commit' .github/workflows
  assert_failure
  run grep -F 'git apply' "$AUTOFIX"
  assert_success
}

@test "the autofix workflow uploads the patch as the lint-fixes-patch artifact" {
  run grep -F 'name: lint-fixes-patch' "$AUTOFIX"
  assert_success
}

filter_regex() {
  # YAML single quotes keep backslashes literal, so the raw value is the regex.
  grep -E '^\s+FILTER_REGEX_EXCLUDE:' "$1" | head -n1 | sed -E "s/^[^:]+:[[:space:]]*'(.*)'[[:space:]]*\$/\1/"
}

@test "both workflows use the same exclude pattern" {
  [ "$(filter_regex "$LINT")" = "$(filter_regex "$AUTOFIX")" ]
}

@test "the exclude pattern matches generated specs and load tests" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ ".github/openapi-spec/spec.yaml" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ ".github/graphql-spec/spec" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "tests/Load/x.js" "$regex"
  assert_success
}

@test "the exclude pattern matches the absolute paths super-linter filters" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/.github/openapi-spec/spec.yaml" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/.github/graphql-spec/spec" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/tests/Load/x.js" "$regex"
  assert_success
}

@test "the exclude pattern does not match regular sources" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "src/a.yml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/src/a.yml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/docs/tests/Loader.md" "$regex"
  assert_failure
}

@test "the exclude pattern matches only repository-root paths" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "docs/tests/Load/example.yaml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/docs/tests/Load/example.yaml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "docs/.github/openapi-spec/spec.yaml" "$regex"
  assert_failure
}
