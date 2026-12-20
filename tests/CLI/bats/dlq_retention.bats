#!/usr/bin/env bats
# Tests of scripts/service/dlq-retention.py on a copy of the topic list and of the topic creation script. The script is
# called directly, because Make reports every failed recipe with status 2 and the tests assert status 1.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=repository

setup() {
  _common_setup
  script="${REPO_ROOT}/scripts/service/dlq-retention.py"
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/deploy/kafka" "${tree}/scripts/compose"
  cp "${REPO_ROOT}/deploy/kafka/topics.yaml" "${tree}/deploy/kafka/topics.yaml"
  cp "${REPO_ROOT}/scripts/compose/kafka-init.sh" "${tree}/scripts/compose/kafka-init.sh"
}

@test "dlq-retention: the repository passes" {
  require_command python3
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 0 ]
  [[ "${output}" == *"every dead-letter topic keeps its messages 14 days or more"* ]]
}

@test "dlq-retention: a dead-letter topic that keeps 13 days fails" {
  require_command python3
  sed -i 's/retention.ms: 2592000000.*/retention.ms: 1123200000/' "${tree}/deploy/kafka/topics.yaml"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"the dead-letter topic user.events.v1.dlq keeps its messages 13 days, less than 14 days"* ]]
}

@test "dlq-retention: a dead-letter topic that keeps exactly 14 days passes" {
  require_command python3
  sed -i 's/retention.ms: 2592000000.*/retention.ms: 1209600000/' "${tree}/deploy/kafka/topics.yaml"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 0 ]
}

@test "dlq-retention: a dead-letter topic without retention fails" {
  require_command python3
  sed -i '/retention.ms: 2592000000/d' "${tree}/deploy/kafka/topics.yaml"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"the dead-letter topic user.events.v1.dlq has no retention.ms"* ]]
}

@test "dlq-retention: a retention that is no number fails" {
  require_command python3
  sed -i 's/retention.ms: 2592000000.*/retention.ms: 30d/' "${tree}/deploy/kafka/topics.yaml"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"which is not a number"* ]]
}

@test "dlq-retention: a topic that is no dead-letter topic may keep less" {
  require_command python3
  run grep -c 'retention.ms: 604800000' "${tree}/deploy/kafka/topics.yaml"
  [ "${output}" -eq 1 ]
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 0 ]
}

@test "dlq-retention: a list without a dead-letter topic fails" {
  require_command python3
  sed -i 's/user.events.v1.dlq/user.events.v1.rejected/' "${tree}/deploy/kafka/topics.yaml"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"no dead-letter topic is declared"* ]]
}

@test "dlq-retention: a retention below 14 days set by the creation script fails" {
  require_command python3
  printf '%s\n' '# kafka-topics.sh --config retention.ms=86400000' >>"${tree}/scripts/compose/kafka-init.sh"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 1 ]
  [[ "${output}" == *"scripts/compose/kafka-init.sh:"*"retention.ms 86400000 is less than 14 days"* ]]
}

@test "dlq-retention: a missing topic list is a usage error" {
  require_command python3
  rm "${tree}/deploy/kafka/topics.yaml"
  run python3 "${script}" --root "${tree}"
  [ "${status}" -eq 2 ]
}
