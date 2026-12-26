#!/usr/bin/env bats
# The weekly rotation of scripts/ci/mutation-plan.sh, with a stand-in for cargo.

# bats file_tags=repository
bats_require_minimum_version 1.5.0

setup() {
  load test_helper
  _common_setup
  scratch="${BATS_TEST_TMPDIR}"
  mkdir -p "${scratch}/copy/scripts/ci" "${scratch}/bin"
  cp "${REPO_ROOT}/scripts/ci/mutation-plan.sh" "${scratch}/copy/scripts/ci/"
  cat >"${scratch}/bin/cargo" <<'STUB'
#!/usr/bin/env bash
for ((i = 1; i <= ${CARGO_LINES:-0}; i++)); do echo mutant; done
STUB
  chmod +x "${scratch}/bin/cargo"
}

# The parts of one scheduled run over $1 mutants in week $2, as `p/n` words on one line.
parts_of() {
  env PATH="${scratch}/bin:${PATH}" EVENT_NAME=schedule CARGO_LINES="$1" MUTATION_WEEK="$2" \
    "${scratch}/copy/scripts/ci/mutation-plan.sh" |
    grep -o '"shard":"[0-9]*/[0-9]*"' | cut -d'"' -f4 | tr '\n' ' '
}

# The words `p/$3` for p from $1 to $2.
range() {
  local p words=''
  for ((p = $1; p <= $2; p++)); do words+="${p}/$3 "; done
  printf '%s' "${words}"
}

@test "mutation-plan: a scope of 24 parts or fewer runs whole every week" {
  run parts_of 720 7
  assert_success
  assert_output "$(range 0 23 24)"
  run parts_of 31 8
  assert_output "0/2 1/2 "
}

@test "mutation-plan: consecutive weeks run consecutive parts and wrap around without a gap" {
  # 1500 mutants are 50 parts: weeks 0, 1 and 2 cover 0-23, 24-47 and 48-49 followed by 0-21.
  run parts_of 1500 0
  assert_output "$(range 0 23 50)"
  run parts_of 1500 1
  assert_output "$(range 24 47 50)"
  run parts_of 1500 2
  assert_output "$(range 48 49 50)$(range 0 21 50)"
}

@test "mutation-plan: a MUTATION_WEEK that is no number exits 2" {
  run --separate-stderr env PATH="${scratch}/bin:${PATH}" EVENT_NAME=schedule CARGO_LINES=1500 \
    MUTATION_WEEK=-1 "${scratch}/copy/scripts/ci/mutation-plan.sh"
  assert_failure 2
  [[ "${stderr}" == *'MUTATION_WEEK'* ]]
}
