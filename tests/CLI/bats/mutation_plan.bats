#!/usr/bin/env bats
# The nightly rotation of scripts/ci/mutation-plan.sh, with a stand-in for cargo.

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

# The parts of one scheduled run over $1 mutants in night $2 without the passed parts $3, as `p/n` words on one line.
parts_of() {
  env PATH="${scratch}/bin:${PATH}" EVENT_NAME=schedule CARGO_LINES="$1" MUTATION_NIGHT="$2" PASSED_PARTS="${3-}" \
    "${scratch}/copy/scripts/ci/mutation-plan.sh" |
    grep -o '"shard":"[0-9]*/[0-9]*"' | cut -d'"' -f4 | tr '\n' ' '
}

# The words `p/$3` for p from $1 to $2.
range() {
  local p words=''
  for ((p = $1; p <= $2; p++)); do words+="${p}/$3 "; done
  printf '%s' "${words}"
}

@test "mutation-plan: a scope of 24 parts or fewer runs whole every night" {
  run parts_of 720 7
  assert_success
  assert_output "$(range 0 23 24)"
  run parts_of 31 8
  assert_output "0/2 1/2 "
}

@test "mutation-plan: consecutive nights run consecutive parts and wrap around without a gap" {
  # 1500 mutants are 50 parts: nights 0, 1 and 2 cover 0-23, 24-47 and 48-49 followed by 0-21.
  run parts_of 1500 0
  assert_output "$(range 0 23 50)"
  run parts_of 1500 1
  assert_output "$(range 24 47 50)"
  run parts_of 1500 2
  assert_output "$(range 48 49 50)$(range 0 21 50)"
}

@test "mutation-plan: a MUTATION_NIGHT that is no number exits 2" {
  run --separate-stderr env PATH="${scratch}/bin:${PATH}" EVENT_NAME=schedule CARGO_LINES=1500 \
    MUTATION_NIGHT=-1 "${scratch}/copy/scripts/ci/mutation-plan.sh"
  assert_failure 2
  [[ "${stderr}" == *'MUTATION_NIGHT'* ]]
}

@test "mutation-plan: a part that passed on this commit makes room for the next one" {
  run parts_of 1500 0 '0/50 2/50 3/49'
  assert_output "1/50 $(range 3 25 50)"
  # The last night of a round finds the parts that are left, wherever they are.
  run parts_of 1500 1 "$(range 0 4 50)$(range 6 49 50)"
  assert_output '5/50 '
}

@test "mutation-plan: with every part passed there is nothing to run" {
  run env PATH="${scratch}/bin:${PATH}" EVENT_NAME=schedule CARGO_LINES=60 MUTATION_NIGHT=3 PASSED_PARTS='0/2 1/2' \
    "${scratch}/copy/scripts/ci/mutation-plan.sh"
  assert_success
  assert_output $'count=0\nshards=[]'
}

@test "mutation-plan: the night changes at noon, so a start after midnight keeps its number" {
  cat >"${scratch}/bin/date" <<'STUB'
#!/usr/bin/env bash
echo "${NOW}"
STUB
  chmod +x "${scratch}/bin/date"
  # Day 1 at 22:30 UTC and day 2 at 01:00 UTC are night 1; day 2 at 12:00 UTC is night 2.
  for now in 167400 176400; do
    export NOW="${now}"
    run parts_of 1500 ''
    assert_output "$(range 24 47 50)"
  done
  export NOW=216000
  run parts_of 1500 ''
  assert_output "$(range 48 49 50)$(range 0 21 50)"
}
