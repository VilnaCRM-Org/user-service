#!/usr/bin/env bats
# Tests of the two scripts of the nightly run: nightly-plan.sh (run the mutation and Bats suites only when main
# changed since they passed) and nightly-alert.sh (one open issue for each failing scheduled run), and of the rule
# of check-invariants.sh that lets those two gates leave the pull-request workflows. A stand-in for gh answers from
# files and records its calls; nothing reads the network.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=repository

setup() {
  _common_setup
  require_command jq
  bin="${BATS_TEST_TMPDIR}/bin"
  calls="${BATS_TEST_TMPDIR}/calls"
  mkdir -p "${bin}"
  : >"${calls}"
  cat >"${bin}/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"${CALLS}"
case "$*" in
  *'/runs?'*) [ "${RUNS_STATUS:-0}" -eq 0 ] || exit "${RUNS_STATUS}"; answer=${RUNS:-'{"workflow_runs":[]}'} ;;
  *'/jobs?'*) answer=${JOBS-} ;;
  'issue list'*) answer=${ISSUES:-[]} ;;
  *) exit 0 ;;
esac
# The filter of the script runs for real.
while [ "$1" != --jq ]; do shift; done
jq -r "$2" <<<"${answer}"
EOF
  chmod +x "${bin}/gh"
  runs='{"workflow_runs":[{"id":7}]}'
  passed="$(jobs_of success)"
  issues='[{"number":3,"title":"Scheduled run failed: Weekly verification"},{"number":12,"title":"Scheduled run failed: Nightly verification"}]'
  export CALLS="${calls}" PATH="${bin}:${PATH}"
  export GITHUB_REPOSITORY=o/r GITHUB_SHA=abc GITHUB_EVENT_NAME=schedule
  export RUN_NAME='Nightly verification' RUN_CONCLUSION=failure RUN_URL=https://example.org/run/1
}

teardown() {
  restore_planted
}

# The jobs of a run whose two suites ended with the given conclusion, under the names that scheduled.yml gives them.
jobs_of() {
  require_command jq
  sed -nE '/^  (mutation-tests|bats):$/,/^    name: /s/^    name: (.*)$/\1/p' "${REPO_ROOT}/.github/workflows/scheduled.yml" |
    jq -Rn --arg conclusion "$1" '{jobs: [inputs | {name: ., conclusion: $conclusion}]}'
}

plan() {
  run --separate-stderr env "$@" "${REPO_ROOT}/scripts/ci/nightly-plan.sh"
  assert_success
}

alert() {
  run env "$@" "${REPO_ROOT}/scripts/ci/nightly-alert.sh"
}

@test "nightly-plan: a commit whose suites passed is not tested again" {
  plan RUNS="${runs}" JOBS="${passed}"
  assert_output 'needed=false'
}

@test "nightly-plan: a green run without the suites, no run and an unreadable answer give needed=true" {
  plan RUNS="${runs}" JOBS="$(jobs_of skipped)"
  assert_output 'needed=true'
  plan RUNS=
  assert_output 'needed=true'
  plan RUNS_STATUS=1
  assert_output 'needed=true'
}

@test "nightly-plan: a run started by hand always runs the suites" {
  plan GITHUB_EVENT_NAME=workflow_dispatch RUNS="${runs}" JOBS="${passed}"
  assert_output 'needed=true'
}

@test "nightly-alert: a failure opens an issue, and the next one comments on it" {
  alert ISSUES='[]'
  assert_success
  run cat "${calls}"
  assert_output --partial 'issue create --title Scheduled run failed: Nightly verification'
  : >"${calls}"
  alert ISSUES="${issues}" RUN_CONCLUSION=cancelled
  assert_success
  run cat "${calls}"
  assert_output --partial 'issue comment 12 --body The run ended as cancelled'
  refute_output --partial 'issue create'
}

@test "nightly-alert: a success closes the open issue and does nothing without one" {
  alert ISSUES="${issues}" RUN_CONCLUSION=success
  assert_success
  run cat "${calls}"
  assert_output --partial 'issue close 12'
  : >"${calls}"
  alert ISSUES='[]' RUN_CONCLUSION=success
  assert_success
  run cat "${calls}"
  refute_output --regexp 'issue (create|close|comment)'
}

@test "nightly-alert: a missing variable fails" {
  alert -u RUN_NAME
  assert_failure
}

# A copy of the files the gate rule reads.
make_tree() {
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/.github" "${tree}/docs"
  cp -R "${REPO_ROOT}/.github/workflows" "${tree}/.github/workflows"
  cp -R "${REPO_ROOT}/make" "${REPO_ROOT}/Makefile" "${tree}/"
  cp "${REPO_ROOT}/docs/repository-settings.md" "${tree}/docs/"
}

gate_findings() {
  run bash -c '"$1" --root "$2" | grep -E "gate target|grants"' _ "${REPO_ROOT}/scripts/check-invariants.sh" "${tree}"
}

@test "invariants: the nightly gates must stay in the scheduled run, and only they may leave the pull request" {
  make_tree
  gate_findings
  assert_output ''
  sed -i 's/make bats /echo bats /; s/make mutation-tests /echo mutation /' "${tree}/.github/workflows/scheduled.yml"
  sed -i 's/make crate-isolation\|make check-crate-isolation/echo/' "${tree}/.github/workflows/quality.yml"
  gate_findings
  assert_line '(d) gate target bats of make ci-list is run by no pull-request workflow'
  assert_line '(d) gate target mutation-tests-diff of make ci-list is run by no pull-request workflow'
  assert_line '(d) gate target check-crate-isolation of make ci-list is run by no pull-request workflow'
}

@test "invariants: only the job nightly-alert may write issues, and only outside pull requests" {
  make_tree
  sed -i 's/^  nightly-alert:/  other:/' "${tree}/.github/workflows/nightly-alert.yml"
  gate_findings
  assert_output '(a) .github/workflows/nightly-alert.yml: job other grants issues: write'
  sed -i 's/^  other:/  nightly-alert:/; s/^  workflow_run:.*/  pull_request:/; /^    workflows: /d; /^    types: /d' \
    "${tree}/.github/workflows/nightly-alert.yml"
  gate_findings
  assert_output '(a) .github/workflows/nightly-alert.yml: job nightly-alert grants issues: write'
}
