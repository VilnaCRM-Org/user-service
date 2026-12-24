#!/usr/bin/env bats
# The one exception of `make validate-invariants` (rule (a), timeout-minutes) and of `make secret-isolation` (rule 5,
# environment): a job that calls a listed workflow of bootstrap-infrastructure at a full commit SHA. Every other job is
# still refused. The scripts are called directly, because Make reports every failed recipe with status 2.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=repository

org='VilnaCRM-Org/bootstrap-infrastructure/.github/workflows'
sha='39155cc08fe2907624a978597ceff3ed65ebf4a8'

setup() {
  _common_setup
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/.github/workflows"
}

# Writes a workflow with one job: <uses> and further lines of the job.
caller() {
  local uses=$1
  shift
  {
    printf '%s\n' 'name: caller' 'on:' '  push:' '    branches: [main]' 'permissions: { }' 'concurrency:' '  group: caller' \
      'jobs:' '  release:' "    if: github.ref == 'refs/heads/main'"
    [ -z "${uses}" ] || printf '    uses: %s\n' "${uses}"
    printf '%s\n' "$@"
  } > "${tree}/.github/workflows/caller.yml"
}

named=('    secrets:' "      COSIGN_PRIVATE_KEY: \${{ secrets.COSIGN_PRIVATE_KEY }}")

invariants() {
  run "${REPO_ROOT}/scripts/check-invariants.sh" --root "${tree}"
}

isolation() {
  require_command python3
  run python3 "${REPO_ROOT}/scripts/service/secret-isolation.py" --root "${tree}"
}

timeout_refused() {
  invariants
  [ "${status}" -eq 1 ]
  [[ "${output}" == *'job release has no timeout-minutes'* ]]
}

environment_refused() {
  isolation
  [ "${status}" -eq 1 ]
  [[ "${output}" == *'job release holds a secret or persisted credentials and runs in no environment'* ]]
}

@test "called workflows: the listed, pinned call needs no timeout and no environment" {
  caller "${org}/service-publish.yml@${sha}" "${named[@]}"
  invariants
  [[ "${output}" != *'timeout-minutes'* ]]
  [[ "${output}" != *'steps or runs-on'* ]]
  isolation
  [ "${status}" -eq 0 ]
}

@test "called workflows: service-ci.yml needs no timeout, but may take no secret" {
  caller "${org}/service-ci.yml@${sha}" "${named[@]}"
  invariants
  [[ "${output}" != *'timeout-minutes'* ]]
  environment_refused
}

@test "called workflows: a workflow of another repository is refused" {
  for other in "someone/bootstrap-infrastructure" "VilnaCRM-Org/website" "VilnaCRM-Org/bootstrap-infrastructure-fork"; do
    caller "${other}/.github/workflows/service-publish.yml@${sha}" "${named[@]}"
    timeout_refused
    environment_refused
  done
}

@test "called workflows: a workflow that is not on the list is refused" {
  for file in promote.yml my-service-publish.yml service-publish.yaml sub/service-publish.yml; do
    caller "${org}/${file}@${sha}" "${named[@]}"
    timeout_refused
    environment_refused
  done
}

@test "called workflows: a workflow of this repository is refused" {
  caller './.github/workflows/service-publish.yml' "${named[@]}"
  timeout_refused
  environment_refused
}

@test "called workflows: a branch, a tag and a short SHA are refused" {
  for ref in main v0.53.0 "${sha:0:12}" "${sha}0" "${sha^^}"; do
    caller "${org}/service-publish.yml@${ref}" "${named[@]}"
    timeout_refused
    environment_refused
  done
  caller "${org}/service-publish.yml" "${named[@]}"
  timeout_refused
  environment_refused
}

@test "called workflows: a job with steps is refused" {
  caller "${org}/service-publish.yml@${sha}" "${named[@]}" '    steps:' '      - run: echo more'
  invariants
  [ "${status}" -eq 1 ]
  [[ "${output}" == *'job release calls a workflow and has steps or runs-on'* ]]
  environment_refused
  caller '' "${named[@]}" '    runs-on: ubuntu-24.04' '    steps:' "      - uses: ${org}/service-publish.yml@${sha}"
  timeout_refused
  environment_refused
}

@test "called workflows: secrets: inherit and a secret outside the named list are refused" {
  caller "${org}/service-publish.yml@${sha}" '    secrets: inherit'
  environment_refused
  caller "${org}/service-publish.yml@${sha}" '    secrets:' "      ALL: \${{ toJSON(secrets) }}"
  environment_refused
  caller "${org}/service-publish.yml@${sha}" "${named[@]}" '    with:' "      build-args: \${{ secrets.COSIGN_PASSWORD }}"
  environment_refused
}

@test "called workflows: a listed call without the main condition is refused" {
  caller "${org}/service-publish.yml@${sha}" "${named[@]}"
  sed -i "/^    if:/d" "${tree}/.github/workflows/caller.yml"
  isolation
  [ "${status}" -eq 1 ]
  [[ "${output}" == *'has no refs/heads/main condition'* ]]
}

@test "called workflows: a second uses: line is refused, whatever holds it" {
  local listed="${org}/service-publish.yml@${sha}" other="someone/other/.github/workflows/x.yml@${sha}"
  caller "${other}" '    with: {' "    uses: ${listed}" '    }'
  timeout_refused
  caller "${other}" '    name: "x' "    uses: ${listed}\""
  timeout_refused
  caller "${other}" "    uses: ${listed}"
  timeout_refused
  caller "${listed}" "    uses: ${other}"
  timeout_refused
  caller "${listed}" "    \"uses\": ${other}"
  timeout_refused
}

@test "called workflows: a .yaml file is read like a .yml file" {
  caller "${org}/service-publish.yml@${sha}" '    secrets: inherit'
  mv "${tree}/.github/workflows/caller.yml" "${tree}/.github/workflows/caller.yaml"
  environment_refused
}

@test "called workflows: a real call that is hidden behind the text of a listed one is refused" {
  local listed="${org}/service-publish.yml@${sha}" other="someone/other/.github/workflows/x.yml@${sha}"
  caller '' '    name: "a' "    uses: ${listed}" 'foo: "' "    uses: ${other}"
  isolation
  [ "${status}" -eq 1 ]
  [[ "${output}" == *'calls a workflow that is not on the list'* ]]
  # A carriage return, U+0085 and U+2028 as bytes, because the shell writes \u escapes by the locale.
  for break in $'\r' $'\xc2\x85' $'\xe2\x80\xa8'; do
    caller '' "    name: x #${break}    uses: ${other}"
    isolation
    [ "${status}" -eq 2 ]
    [[ "${output}" == *'a line break that is no newline'* ]]
  done
}

@test "called workflows: a call without a secret is still held to the list" {
  caller "${org}/service-ci.yml@${sha}"
  isolation
  [ "${status}" -eq 0 ]
  for uses in "someone/other/.github/workflows/x.yml@${sha}" "${org}/service-ci.yml@main" "${org}/promote.yml@${sha}"; do
    caller "${uses}"
    isolation
    [ "${status}" -eq 1 ]
    [[ "${output}" == *'calls a workflow that is not on the list'* ]]
  done
}

@test "called workflows: a repeated key is refused" {
  caller "${org}/service-ci.yml@${sha}" '    name: one' '    name: two'
  isolation
  [ "${status}" -eq 2 ]
  [[ "${output}" == *'is repeated'* ]]
}

@test "called workflows: a step that reads the whole secrets context is refused" {
  caller '' '    runs-on: ubuntu-24.04' '    steps:' '      - run: env' '        env:' "          ALL: \${{ toJSON(secrets) }}"
  environment_refused
}
