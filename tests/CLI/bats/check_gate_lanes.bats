#!/usr/bin/env bats
# Tests of scripts/service/check-gate-lanes.py on a copy of the lane list, the chart and the smoke scripts. The script is
# called directly, because Make reports every failed recipe with status 2 and the tests assert status 1.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=repository

setup() {
  _common_setup
  script="${REPO_ROOT}/scripts/service/check-gate-lanes.py"
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/deploy/helm" "${tree}/tests" "${tree}/.github"
  cp -R "${REPO_ROOT}/deploy/helm/user-service" "${tree}/deploy/helm/user-service"
  cp -R "${REPO_ROOT}/tests/deployed-smoke" "${tree}/tests/deployed-smoke"
  cp -R "${REPO_ROOT}/.github/openapi-spec" "${tree}/.github/openapi-spec"
}

@test "check-gate-lanes: the repository passes" {
  require_command python3
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 0 ]
  [[ "${output}" == *"every lane is declared"* ]]
}

@test "check-gate-lanes: removing a lane from the list fails" {
  require_command python3
  sed -i '/^gate schemathesis$/d' "${tree}/tests/deployed-smoke/lanes.txt"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"the gate lane \`schemathesis\` is not listed"* ]]
}

@test "check-gate-lanes: removing the canary smoke from the list fails" {
  require_command python3
  sed -i '/^analysis canary-smoke$/d' "${tree}/tests/deployed-smoke/lanes.txt"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"canary-smoke"* ]]
}

@test "check-gate-lanes: removing a lane from the values fails" {
  require_command python3
  python3 - "${tree}/deploy/helm/user-service/values.yaml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
text = re.sub(r"    k6-smoke:\n(?:      .*\n)+", "", text)
open(path, "w").write(text)
PY
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"the gate lane \`k6-smoke\` has no entry under gate.lanes"* ]]
}

@test "check-gate-lanes: an undeclared Job fails" {
  require_command python3
  python3 - "${tree}/deploy/helm/user-service/values.yaml" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
text = text.replace("    k6-smoke:\n", "    extra:\n      enabled: true\n      deadlineSeconds: 60\n    k6-smoke:\n", 1)
open(path, "w").write(text)
PY
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"undeclared Job"* ]]
}

@test "check-gate-lanes: a lane switched off in TEST fails" {
  require_command python3
  python3 - "${tree}/deploy/helm/user-service/values-test.yaml" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
text = text.replace("    smoke:\n", "    smoke:\n      enabled: false\n", 1)
open(path, "w").write(text)
PY
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"the gate lane \`smoke\` is switched off"* ]]
}

@test "check-gate-lanes: a stale copy of the smoke scripts fails and --sync repairs it" {
  require_command python3
  echo '// drift' >> "${tree}/tests/deployed-smoke/read-only.js"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"differs from"* ]]
  run python3 "${script}" --root "${tree}" --sync
  [ "${status}" -eq 0 ]
}

@test "check-gate-lanes: a directory that is no chart is a usage error" {
  require_command python3
  run python3 "${script}" --root "${BATS_TEST_TMPDIR}"
  [ "${status}" -eq 2 ]
}
