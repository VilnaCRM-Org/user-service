#!/usr/bin/env bats
# Tests of scripts/service/flags-lint.sh on small trees generated in the test's temporary directory. The script is
# called directly, because Make reports every failed recipe with status 2 and the tests assert status 1.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=repository

setup() {
  _common_setup
  script="${REPO_ROOT}/scripts/service/flags-lint.sh"
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/deploy/flags" "${tree}/crates/x/src"
  cp "${REPO_ROOT}/deploy/flags/test.yaml" "${tree}/deploy/flags/test.yaml"
  cp "${REPO_ROOT}/deploy/flags/prod.yaml" "${tree}/deploy/flags/prod.yaml"
}

teardown() {
  restore_planted
}

# Edits a flag file: `edit FILE PYTHON` runs PYTHON with the parsed document in `d` and writes it back.
edit() {
  require_command python3
  python3 -c 'import sys, yaml
path = sys.argv[1]
d = yaml.safe_load(open(path))
exec(sys.argv[2])
yaml.safe_dump(d, open(path, "w"))' "$1" "$2"
}

# Appends a rollout step of `percent` per cent to the exposure flag of the generated test file.
add_step() {
  edit "${tree}/deploy/flags/test.yaml" "d['user-service.k8s-exposure']['scheduledRollout'] = [{'date': '2027-01-01T00:00:00Z', 'defaultRule': {'percentage': {'enabled': $1, 'disabled': 100 - $1}}}]"
}

sign_record() {
  printf 'signed: true\nsigned_by: owner\nsigned_at: 2027-01-01\n' >"${tree}/deploy/flags/availability-record.yaml"
}

@test "the files of the repository pass" {
  run "${script}" --root "${REPO_ROOT}"
  assert_success
  assert_output ""
}

@test "the exposure flag is off by default and declares the ladder" {
  require_command python3
  run python3 -c 'import sys, yaml
f = yaml.safe_load(open(sys.argv[1]))["user-service.k8s-exposure"]
print(f["defaultRule"]["variation"], ",".join(str(x) for x in f["metadata"]["exposureLadder"]))' "${REPO_ROOT}/deploy/flags/prod.yaml"
  assert_success
  assert_output "disabled qa,1,5,25,50,100"
}

@test "a flag whose default rule serves the on variation fails" {
  edit "${tree}/deploy/flags/test.yaml" "d['user-service.k8s-exposure']['defaultRule']['variation'] = 'enabled'"
  run "${script}" --root "${tree}"
  assert_failure 1
  assert_output --partial "the default rule does not serve the off variation"
}

@test "a flag without a default rule fails" {
  edit "${tree}/deploy/flags/test.yaml" "del d['user-service.k8s-exposure']['defaultRule']"
  run "${script}" --root "${tree}"
  assert_failure 1
  assert_output --partial "the default rule does not serve the off variation"
}

@test "a file without the exposure flag fails" {
  edit "${tree}/deploy/flags/prod.yaml" "del d['user-service.k8s-exposure']; d['other'] = {'variations': {'on': True, 'off': False}, 'defaultRule': {'variation': 'off'}}"
  run "${script}" --root "${tree}"
  assert_failure 1
  assert_output --partial "user-service.k8s-exposure is not defined"
}

@test "a wrong ladder fails" {
  edit "${tree}/deploy/flags/test.yaml" "d['user-service.k8s-exposure']['metadata']['exposureLadder'] = ['qa', 1, 10]"
  run "${script}" --root "${tree}"
  assert_failure 1
  assert_output --partial "must declare metadata.exposureLadder"
}

@test "a flag that the code reads and no file defines fails" {
  printf 'const K: Flag = Flag::off("user-service.removed");\n' >"${tree}/crates/x/src/lib.rs"
  run "${script}" --root "${tree}"
  assert_failure 1
  assert_output --partial "flag user-service.removed is read by the code but defined in no deploy flag file"
}

@test "a flag that the code reads and a file defines passes" {
  printf 'const K: Flag = Flag::off("user-service.k8s-exposure");\n' >"${tree}/crates/x/src/lib.rs"
  run "${script}" --root "${tree}"
  assert_success
}

@test "a step of 5 per cent passes without a record" {
  add_step 5
  run "${script}" --root "${tree}"
  assert_success
}

@test "a step above 5 per cent fails without a signed record" {
  add_step 25
  run "${script}" --root "${tree}"
  assert_failure 1
  assert_output --partial "a step above 5 % needs a signed availability record"
}

@test "a step above 5 per cent fails with an unsigned record" {
  add_step 25
  printf 'signed: false\n' >"${tree}/deploy/flags/availability-record.yaml"
  run "${script}" --root "${tree}"
  assert_failure 1
}

@test "a step above 5 per cent passes with a signed record" {
  add_step 25
  sign_record
  run "${script}" --root "${tree}"
  assert_success
}

@test "a missing file is a usage error" {
  run "${script}" --root "${tree}" "${tree}/deploy/flags/missing.yaml"
  assert_failure 2
}
