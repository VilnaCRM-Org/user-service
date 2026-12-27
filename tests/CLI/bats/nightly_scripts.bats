#!/usr/bin/env bats
# Tests of the two scripts of the nightly run: nightly-plan.sh (leave out what already passed
# on this commit) and nightly-alert.sh (one open issue for each failing scheduled run), and of the rule
# of check-invariants.sh that lets the job nightly-alert write issues. A stand-in for gh answers from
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
  passed="$(jobs_of success success success)"
  issues='[{"number":3,"title":"Scheduled run failed: Weekly verification"},{"number":12,"title":"Scheduled run failed: Nightly verification"}]'
  export CALLS="${calls}" PATH="${bin}:${PATH}"
  export GITHUB_REPOSITORY=o/r GITHUB_SHA=abc GITHUB_EVENT_NAME=schedule
  export RUN_NAME='Nightly verification' RUN_CONCLUSION=failure RUN_URL=https://example.org/run/1
}

teardown() {
  restore_planted
}

# The jobs of a run: the mutation parts and the Bats suite, under the names that scheduled.yml gives them, each with the
# given conclusion: jobs_of <part 0/3> <part 1/3> <Bats>.
jobs_of() {
  require_command jq
  local shard bats
  shard="$(sed -nE '/^  mutation-shard:$/,/^    name: /s/^    name: (.*)\$\{\{ matrix\.shard \}\}$/\1/p' "${REPO_ROOT}/.github/workflows/scheduled.yml")"
  bats="$(sed -nE '/^  bats:$/,/^    name: /s/^    name: (.*)$/\1/p' "${REPO_ROOT}/.github/workflows/scheduled.yml")"
  jq -n --arg shard "${shard}" --arg bats "${bats}" --args \
    '{jobs: [{name: "\($shard)0/3", conclusion: $ARGS.positional[0]}, {name: "\($shard)1/3", conclusion: $ARGS.positional[1]}, {name: $bats, conclusion: $ARGS.positional[2]}]}' "$@"
}

plan() {
  run --separate-stderr env "$@" "${REPO_ROOT}/scripts/ci/nightly-plan.sh"
  assert_success
}

alert() {
  run env "$@" "${REPO_ROOT}/scripts/ci/nightly-alert.sh"
}

@test "nightly-plan: what passed on this commit is not tested again, each mutation part for itself" {
  plan RUNS="${runs}" JOBS="${passed}"
  assert_output $'bats=false\npassed=0/3 1/3'
  # Only runs of the schedule count: any other run can come from a changed copy of the workflow.
  run grep -c 'runs?head_sha=abc&event=schedule&' "${calls}"
  assert_output 1
  plan RUNS="${runs}" JOBS="$(jobs_of success failure failure)"
  assert_output $'bats=true\npassed=0/3'
}

@test "nightly-plan: a run without the suites, no run and an unreadable answer leave nothing out" {
  plan RUNS="${runs}" JOBS="$(jobs_of skipped skipped skipped)"
  assert_output $'bats=true\npassed='
  plan RUNS=
  assert_output $'bats=true\npassed='
  plan RUNS_STATUS=1
  assert_output $'bats=true\npassed='
}

@test "nightly-plan: a run started by hand tests everything" {
  plan GITHUB_EVENT_NAME=workflow_dispatch RUNS="${runs}" JOBS="${passed}"
  assert_output $'bats=true\npassed='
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
  alert ISSUES="${issues}" RUN_NAME='Weekly verification' RUN_CONCLUSION=success
  assert_success
  run cat "${calls}"
  assert_output --partial 'issue close 3'
  : >"${calls}"
  alert ISSUES='[]' RUN_CONCLUSION=success
  assert_success
  run cat "${calls}"
  refute_output --regexp 'issue (create|close|comment)'
}

@test "nightly-alert: a green night leaves the issue open, because it tested other mutation parts" {
  alert ISSUES="${issues}" RUN_CONCLUSION=success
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
  run bash -c '"$1" --root "$2" | grep -E "make bats|grants|is not a group"' _ "${REPO_ROOT}/scripts/check-invariants.sh" "${tree}"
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

@test "invariants: a Bats group that leaves the nightly matrix is reported" {
  make_tree
  cp -R "${REPO_ROOT}/tests/CLI" "${tree}/tests-cli"
  mkdir -p "${tree}/tests"
  mv "${tree}/tests-cli" "${tree}/tests/CLI"
  sed -i '/^          - group: load$/,+1d' "${tree}/.github/workflows/scheduled.yml"
  run "${REPO_ROOT}/scripts/check-invariants.sh" --root "${tree}"
  assert_line --partial 'tests/CLI/bats/make_load_tests.bats'
  assert_line --partial 'tests/CLI/bats/make_security.bats'
}
