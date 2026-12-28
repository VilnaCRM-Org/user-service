#!/usr/bin/env bats
# bats file_tags=repository
# `make validate-delivery-contract`: the real tree passes, and each rule fails on a copy that breaks it.

load test_helper

setup() {
  _common_setup
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/.github"
  cp -R deploy "${tree}/deploy"
  cp -R .github/workflows "${tree}/.github/workflows"
  script="${REPO_ROOT}/scripts/validate-delivery-contract.sh"
  publish="${tree}/.github/workflows/publish.yml"
  test_values="${tree}/deploy/chart/values-test.yaml"
  prod_values="${tree}/deploy/chart/values-prod.yaml"
  values="${tree}/deploy/chart/values.yaml"
}

teardown() {
  restore_planted
}

# Edits a copied file in place and fails when the edit changed nothing, so no test passes by accident.
edit() {
  local expression="$1" file="$2"
  cp "${file}" "${file}.before"
  sed -i.bak "${expression}" "${file}"
  ! cmp -s "${file}" "${file}.before"
}

refused() {
  run "${script}" "${tree}"
  assert_failure 1
  assert_output --partial "$1"
}

@test "make validate-delivery-contract accepts the repository" {
  run make --no-print-directory validate-delivery-contract
  assert_success
}

@test "the copy of the repository is accepted before it is broken" {
  run "${script}" "${tree}"
  assert_success
}

@test "a missing publish workflow is refused" {
  rm "${publish}"
  refused "publish.yml is missing"
}

@test "a called workflow at a tag or branch is refused" {
  edit 's/service-publish.yml@[0-9a-f]*/service-publish.yml@main/' "${publish}"
  refused "service-publish.yml at a 40-character commit"
}

@test "a publish without the chart is refused" {
  edit '/chart: deploy\/chart/d' "${publish}"
  refused "chart: deploy/chart"
}

@test "a publish that names an image stage as the registry target is refused" {
  edit 's/^      dockerfile: Dockerfile$/&\n      target: prod/' "${publish}"
  refused "must not pass 'target'"
}

@test "a publish that a release record change starts is refused" {
  edit '/paths-ignore/d' "${publish}"
  refused "paths-ignore"
}

@test "a publish that a pull request can start is refused" {
  edit 's/^on:$/on:\n  pull_request:/' "${publish}"
  refused "may be started by a push only"
}

@test "a service-ci that checks out the pull request is refused" {
  printf '    steps:\n      - uses: actions/checkout@0000000000000000000000000000000000000000\n' >>"${tree}/.github/workflows/service-ci.yml"
  refused "must not check out"
}

@test "a service-ci without the pull_request_target trigger is refused" {
  edit 's/^  pull_request_target:.*/  pull_request:/' "${tree}/.github/workflows/service-ci.yml"
  refused "must run on pull_request_target only"
}

@test "another spelling of the events is refused" {
  local spelling
  for spelling in 'on: [push, pull_request]' 'on: pull_request' 'on: {push: {}, pull_request: {}}' '"on":'; do
    cp .github/workflows/publish.yml "${publish}"
    edit "s/^on:$/${spelling}/" "${publish}"
    refused "may be started by a push only"
  done
  cp .github/workflows/publish.yml "${publish}"
  edit 's/^on:$/on:\n  "pull_request":/' "${publish}"
  refused "may be started by a push only"
}

@test "a publish whose signer is another commit is refused" {
  edit "s/SIGNER_REF: .*/SIGNER_REF: $(printf '0%.0s' {1..40})/" "${publish}"
  refused "SIGNER_REF must be the commit"
}

@test "a job that is switched off is refused" {
  local condition
  for condition in 'false' "'false'" "\${{ false }}" "\${{ false \\&\\& true }}" "\${{ vars.X == 1 \\&\\& false }}" '>'; do
    cp .github/workflows/publish.yml "${publish}"
    edit "s|^    if: .*|    if: ${condition}|" "${publish}"
    refused "switch a job off"
  done
  edit 's/^  release:$/  release:\n    if: false/' "${tree}/.github/workflows/service-ci.yml"
  refused "service-ci.yml: must not switch a job off"
}

@test "a service-ci with a step, a flow mapping or another call is refused" {
  local addition
  for addition in '    steps: [{run: make}]' '    steps:' '  other: {uses: ./.github/workflows/tests.yml}' \
    '    uses: ./.github/workflows/tests.yml'; do
    cp .github/workflows/service-ci.yml "${tree}/.github/workflows/service-ci.yml"
    printf '%s\n' "${addition}" >>"${tree}/.github/workflows/service-ci.yml"
    refused "service-ci.yml"
  done
}

@test "a release record that is neither the placeholder nor complete is refused" {
  echo 'source-sha: "abc"' >>"${tree}/deploy/chart/release.yaml"
  refused "placeholder or a complete record"
}

@test "a complete release record is accepted" {
  local digest
  digest="sha256:$(printf '1%.0s' {1..64})"
  cat >>"${tree}/deploy/chart/release.yaml" <<RECORD
source-sha: "$(printf 'a%.0s' {1..40})"
image:
  digest: "${digest}"
chart:
  version: "0.1.0"
  digest: "${digest}"
RECORD
  run "${script}" "${tree}"
  assert_success
}

@test "a chart without the analysis is refused" {
  edit '/^  analysis:$/,/minRequestRate/ s/enabled: true/enabled: false/' "${values}"
  refused "analysis.enabled must be true"
}

@test "a canary without traffic routing is refused" {
  edit '/trafficRouting:/,+1 s/enabled: true/enabled: false/' "${values}"
  refused "trafficRouting.enabled must be true"
}

@test "a zero request rate is refused" {
  edit 's/minRequestRate: 0.5/minRequestRate: 0/' "${values}"
  refused "minRequestRate must be above zero"
}

@test "an environment that turns the analysis off is refused" {
  printf '  analysis:\n    enabled: false\n' >>"${prod_values}"
  refused "values-prod.yaml: analysis.enabled must be true"
}

@test "a test canary without one of the three analyses is refused" {
  edit '/templateName: latency-p95/d' "${test_values}"
  refused "values-test.yaml: every canary weight"
}

@test "a prod canary whose last weight is not analysed is refused" {
  edit '/^  httpRoute:$/i\      - setWeight: 75' "${prod_values}"
  refused "values-prod.yaml: every canary weight"
}

@test "a canary weight above 80 is refused" {
  edit 's/setWeight: 50/setWeight: 90/' "${test_values}"
  refused "values-test.yaml: every canary weight"
}

@test "a layers file that drops layer 1 or names a layer without a check is refused" {
  echo 2 >"${tree}/deploy/verify/layers.txt"
  refused "must list layer 1"
  assert_output --partial "layer '2' has no check"
}
