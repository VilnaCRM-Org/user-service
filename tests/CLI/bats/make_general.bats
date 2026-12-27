#!/usr/bin/env bats
# Tests of the targets that are not gates and of the surface behaviour, with their negative tests
# (architecture-delivery.md "CLI Tests (Bats)", file make_general.bats).

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=surface

setup() {
  _common_setup
  tmp="$(mktemp -d)"
}

teardown() {
  restore_planted
  [[ -z "${tmp:-}" ]] || rm -rf -- "${tmp}"
}

# Runs the assistant hook with the path of an edit on standard input (the hook itself needs jq).
run_hook() {
  local mode="$1" path="$2"
  require_command jq
  run bash -c 'jq -n --arg path "$2" "{tool_input: {file_path: \$path}}" | CLAUDE_PROJECT_DIR="$3" scripts/claude/guard-protected-files.sh "$1"' \
    _ "${mode}" "${path}" "${REPO_ROOT}"
}

# --- help and doctor ---------------------------------------------------------------------------------------

@test "make with no target prints the three header lines" {
  run make --no-print-directory
  assert_success
  assert_line --index 0 'Usage:'
  assert_line --index 1 '  make [target] [arg="val"...]'
  assert_line --index 2 'Targets:'
}

@test "make help prints the three header lines and the same text as make" {
  run make --no-print-directory help
  assert_success
  assert_line --index 0 'Usage:'
  assert_line --index 1 '  make [target] [arg="val"...]'
  assert_line --index 2 'Targets:'
  local default
  default="$(make --no-print-directory)"
  assert_equal "${output}" "${default}"
}

@test "every target of the Makefile database has a help line" {
  local targets helped missing
  targets="$(make -pRrq : 2>/dev/null | awk -F: '/^[a-zA-Z0-9][^$#\/\t=]*:([^=]|$)/ {print $1}' | grep -vx 'Makefile' | sort -u)"
  helped="$(make --no-print-directory help | awk 'NR>3 {print $1}' | sort -u)"
  [[ -n "${targets}" ]]
  missing="$(comm -23 <(printf '%s\n' "${targets}") <(printf '%s\n' "${helped}"))"
  assert_equal "${missing}" ""
}

@test "FR62: the 40 PHP target names are targets of make help" {
  # The 40 names of prd.md FR62, in its order: the targets of the PHP template that keep their name and capability.
  local names=(
    help start up build stop down sh logs new-logs purge clean install update setup-test-db setup-load-test-db
    validate-configuration check-requirements check-security unit-tests integration-tests all-tests test bats
    tests-with-coverage coverage-html coverage-xml generate-openapi-spec generate-graphql-spec validate-openapi-spec
    openapi-diff schemathesis-validate smoke-load-tests average-load-tests stress-load-tests spike-load-tests load-tests
    execute-load-tests-script ci all ci-sequential
  )
  local helped name missing=''
  assert_equal "${#names[@]}" 40
  assert_equal "$(printf '%s\n' "${names[@]}" | sort | uniq -d)" ''
  run --separate-stderr make --no-print-directory help
  assert_success
  # The first column of every line of standard output after the three header lines is a target name.
  helped="$(awk 'NR > 3 {print $1}' <<<"${output}")"
  [[ -n "${helped}" ]] || fail 'make help printed no targets'
  for name in "${names[@]}"; do
    grep -qxF -- "${name}" <<<"${helped}" || missing="${missing} ${name}"
  done
  [[ -z "${missing}" ]] || fail "FR62: PHP target names missing from make help:${missing}"
}

@test "FR55(a): features/health_check.feature is the PHP template file" {
  # The SHA-256 of features/health_check.feature of the PHP template. The end-to-end gate runs that file unmodified
  # (FR55(a), NFR30), so it changes only together with the PHP template; a service adds scenarios in a file of its own.
  local file=features/health_check.feature expected=791ed4cb717c438e1c86dd72147074fa173063e72f030b1196f08054cf4bf7af
  local actual reason
  reason="FR55(a), NFR30: ${file} must stay identical to the PHP template's file and changes only together with it"
  [[ -f "${file}" ]] || fail "${reason}; the file is missing"
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "${file}" | cut -d ' ' -f 1)"
  else
    actual="$(shasum -a 256 "${file}" | cut -d ' ' -f 1)"
  fi
  [[ "${actual}" == "${expected}" ]] || fail "${reason}; its sha256 is ${actual}, the PHP file's is ${expected}"
}

@test "FR97: .coderabbit.yaml is the PHP template file with the request-changes workflow" {
  # The CodeRabbit configuration of FR97 enables the request-changes workflow (`request_changes_workflow: true` under
  # `reviews:`) and is the PHP template's .coderabbit.yaml, whose SHA-256 is below. The review App reads the file
  # outside every workflow, so no other gate notices a missing file or another value.
  local file=.coderabbit.yaml expected=f48b563190bff75997715046c487790732c2331e5206b2985a30c41641e78641
  local actual reason setting='reviews.request_changes_workflow: true'
  reason="FR97: ${file} must stay identical to the PHP template's file and changes only together with it"
  [[ -f "${file}" ]] || fail "FR97: ${file} is missing"
  awk '
    /^reviews:$/ { inside = 1; next }
    /^[^[:space:]#]/ { inside = 0 }
    inside && /^  request_changes_workflow: true$/ { found = 1 }
    END { exit !found }' "${file}" ||
    fail "FR97: ${file} must set ${setting} (the line '  request_changes_workflow: true' under 'reviews:')"
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "${file}" | cut -d ' ' -f 1)"
  else
    actual="$(shasum -a 256 "${file}" | cut -d ' ' -f 1)"
  fi
  [[ "${actual}" == "${expected}" ]] || fail "${reason}; its sha256 is ${actual}, the PHP file's is ${expected}"
}

@test "make doctor passes and prints the platform line first" {
  run make --no-print-directory doctor
  assert_success
  assert_line --index 0 --regexp '^Platform: [a-z0-9]+/[A-Za-z0-9_]+ \((verified in CI|not verified in CI)\)$'
  refute_output --partial '[MISSING]'
  refute_output --partial '[OUTDATED]'
}

# --- the aggregate ---------------------------------------------------------------------------------------------

@test "make ci-list equals the verification block of AGENTS.md" {
  local listed block
  listed="$(make --no-print-directory ci-list)"
  block="$(awk '/<!-- verification:start -->/ {on = 1; next} /<!-- verification:end -->/ {on = 0} on' AGENTS.md |
    awk '/^[`][`][`]/ {next} /^make / {sub(/^make /, ""); print}')"
  [[ -n "${block}" ]]
  assert_equal "${listed}" "${block}"
}

@test "make -n ci-full shows the five stages in order" {
  run make -n ci-full
  assert_success
  # shellcheck disable=SC2016 # the dollar sign belongs to the recipe text
  assert_line 'for stage in ci-preflight ci-static-analysis ci-tests ci-contracts ci-delivery; do make --no-print-directory $stage; done'
  # The first gate of every stage, in the order of the stages.
  local gates=(validate-configuration format-check setup-test-db validate-contract-snapshots build-prod-image)
  local previous=0 gate line
  for gate in "${gates[@]}"; do
    line="$(awk -v gate="make --no-print-directory ${gate}" '$0 == gate {print NR; exit}' <<<"${output}")"
    [[ -n "${line}" ]] || fail "the dry run of make ci-full does not start ${gate}"
    [[ "${line}" -gt "${previous}" ]] || fail "${gate} is out of order"
    previous="${line}"
  done
}

@test "make -n ci-full and make -n ci with CI set run exactly the gates of make ci-list, in the same order" {
  local planned listed target
  run make --no-print-directory ci-list
  assert_success
  listed="${output}"
  # The recipe of every stage has one line per gate; the stage targets themselves are reached through the loop of `ci-full`.
  for target in "ci-full" "ci CI=1"; do
    # shellcheck disable=SC2086 # the target and the variable are two words
    run make -n ${target}
    assert_success
    planned="$(awk '/^make --no-print-directory [a-z0-9-]+$/ && $3 != "doctor" && $3 != "ci-full" {print $3}' <<<"${output}")"
    [[ -n "${planned}" ]]
    assert_equal "${planned}" "${listed}"
  done
}

@test "make -n ci without CI runs the preflight stage, then two stages in parallel and the contracts stage, and not the delivery stage" {
  local listed gate
  run make --no-print-directory ci-list
  assert_success
  listed="${output}"
  run make -n ci CI=
  assert_success
  assert_output --partial 'make --no-print-directory ci-preflight'
  assert_output --partial 'CI_JOBS="2"'
  assert_line --regexp 'scripts/run-ci-stages\.sh ci-static-analysis ci-tests$'
  # The contracts stage rewrites the snapshots that the parallel stages read.
  [[ "${output}" == *'scripts/run-ci-stages.sh ci-static-analysis ci-tests'*'make --no-print-directory ci-contracts'* ]] ||
    fail 'the contracts stage does not follow the parallel stages'
  refute_output --partial 'ci-delivery'
  assert_output --partial 'make ci-full runs it'
  # The preflight gates run in the dry run itself; the other stages are started by the parallel make, so the delivery
  # gates are absent and the first gate of the list is present.
  assert_line 'make --no-print-directory validate-configuration'
  for gate in $(tail -n 5 <<<"${listed}"); do
    refute_line "make --no-print-directory ${gate}"
  done
  # CI_JOBS is the caller's to set.
  run make -n ci CI= CI_JOBS=1
  assert_success
  assert_output --partial 'CI_JOBS="1"'
}

# A stand-in for make: `slow` ends after `bad`, `bad` fails, every stage reports the jobserver flags it was given.
stage_make_stub() {
  cat >"${tmp}/make" <<'STUB'
#!/bin/bash
stage="${*: -1}"
echo "${stage} begins, MAKEFLAGS=[${MAKEFLAGS:-}]"
[[ "${stage}" != slow ]] || sleep 1
echo "${stage} ends"
[[ "${stage}" != bad ]] || exit 3
STUB
  chmod +x "${tmp}/make"
}

@test "run-ci-stages.sh prints each stage as one block, waits for all and names every failed stage" {
  stage_make_stub
  MAKE_COMMAND="${tmp}/make" run scripts/run-ci-stages.sh slow bad good
  assert_failure 1
  assert_line 'Failed stages: bad'
  assert_line 'slow ends'
  [[ "${output}" == *"slow begins, MAKEFLAGS=[${MAKEFLAGS:-}]"$'\n''slow ends'* ]] || fail "the output of slow is not one block"
  MAKE_COMMAND="${tmp}/make" CI_JOBS=1 run scripts/run-ci-stages.sh slow good
  assert_success
  refute_output --partial 'Failed stages'
  CI_JOBS=0 run scripts/run-ci-stages.sh good
  assert_failure 2
}

@test "an interrupt of run-ci-stages.sh ends the running stages and starts nothing after them" {
  # A stage of two gates: the command of the first one runs until it is stopped, the second one leaves a mark.
  cat >"${tmp}/make" <<STUB
#!/bin/bash
bash -c 'echo "\$\$" >>"${tmp}/pids"; sleep 30; true'
touch "${tmp}/second-gate"
STUB
  chmod +x "${tmp}/make"
  local signal expected runner status pid state
  for signal in HUP INT TERM; do
    expected=$((128 + $(kill -l "${signal}")))
    rm -f -- "${tmp}/pids"
    # A process group of its own, signalled as a whole, is what a terminal does on Ctrl-C.
    set -m
    MAKE_COMMAND="${tmp}/make" scripts/run-ci-stages.sh one two >/dev/null 2>&1 3>&- &
    runner=$!
    set +m
    for _ in {1..50}; do
      [[ ! -f "${tmp}/pids" || "$(wc -l <"${tmp}/pids")" -lt 2 ]] || break
      sleep 0.1
    done
    kill -s "${signal}" -- "-${runner}"
    status=0
    wait "${runner}" || status=$?
    assert_equal "${status}" "${expected}"
    [[ "$(wc -l <"${tmp}/pids")" -eq 2 ]] || fail 'the two stages did not start'
    while read -r pid; do
      # A process that ended and was not reaped yet (state Z) is gone; the others get two seconds.
      for _ in {1..20}; do
        state="$(ps -o stat= -p "${pid}" || true)"
        [[ -n "${state}" && "${state}" != Z* ]] || break
        sleep 0.1
      done
      [[ -z "${state}" || "${state}" == Z* ]] || fail "a command of a stage outlived SIG${signal}"
    done <"${tmp}/pids"
    assert_not_exists "${tmp}/second-gate"
  done
}

@test "run-ci-stages.sh kills a stage that ignores the signals and reports nothing left" {
  cat >"${tmp}/make" <<STUB
#!/bin/bash
trap '' HUP INT TERM
sleep 30 &
echo "\$!" >"${tmp}/child"
wait
STUB
  chmod +x "${tmp}/make"
  local runner status=0 state
  MAKE_COMMAND="${tmp}/make" scripts/run-ci-stages.sh stubborn >/dev/null 2>"${tmp}/errors" 3>&- &
  runner=$!
  for _ in {1..50}; do
    [[ ! -s "${tmp}/child" ]] || break
    sleep 0.1
  done
  [[ -s "${tmp}/child" ]] || fail 'the stage did not start its command'
  kill -s TERM "${runner}"
  wait "${runner}" || status=$?
  assert_equal "${status}" 143
  state="$(ps -o stat= -p "$(cat "${tmp}/child")" || true)"
  [[ -z "${state}" || "${state}" == Z* ]] || fail 'a command of the stage outlived the runner'
  assert_equal "$(cat "${tmp}/errors")" ''
}

@test "run-ci-stages.sh ends when the reader of its output is gone and fails for a stage killed from outside" {
  # The reader leaves in the middle of the first stage, whose output is more than a pipe holds.
  printf '#!/bin/bash\nseq 100000\n' >"${tmp}/make"
  chmod +x "${tmp}/make"
  # The alarm of Perl is the deadline: macOS has no timeout.
  local script='set -o pipefail; perl -e "alarm shift; exec @ARGV" 20 scripts/run-ci-stages.sh one two | head -n 3'
  MAKE_COMMAND="${tmp}/make" run bash -c "${script}"
  assert_failure 141
  # shellcheck disable=SC2016 # the dollar sign belongs to the stand-in
  printf '#!/bin/bash\nkill -s KILL "$PPID"\n' >"${tmp}/make"
  MAKE_COMMAND="${tmp}/make" run perl -e 'alarm shift; exec @ARGV' 20 scripts/run-ci-stages.sh one
  assert_failure 1
  assert_line 'Failed stages: one'
}

@test "run-ci-stages.sh ends what a killed stage left and refuses a stage that is named twice" {
  cat >"${tmp}/make" <<STUB
#!/bin/bash
sleep 30 &
echo "\$!" >"${tmp}/child"
kill -s KILL "\$PPID"
wait
STUB
  chmod +x "${tmp}/make"
  local state
  MAKE_COMMAND="${tmp}/make" run perl -e 'alarm shift; exec @ARGV' 20 scripts/run-ci-stages.sh one
  assert_failure 1
  [[ -s "${tmp}/child" ]] || fail 'the stage did not start its command'
  state="$(ps -o stat= -p "$(cat "${tmp}/child")" || true)"
  [[ -z "${state}" || "${state}" == Z* ]] || fail 'the command of the killed stage outlived the runner'
  run scripts/run-ci-stages.sh one one
  assert_failure 2
  assert_output 'run-ci-stages: a stage is named twice'
}

@test "SIGTERM ends run-ci-stages.sh at once while the reader of its output is stalled" {
  printf '#!/bin/bash\nseq 100000\n' >"${tmp}/make"
  chmod +x "${tmp}/make"
  mkfifo "${tmp}/pipe"
  # The reader opens the pipe and never reads from it.
  (exec 9<"${tmp}/pipe" 3>&- && exec sleep 10) &
  local reader=$! runner status=0 started
  MAKE_COMMAND="${tmp}/make" scripts/run-ci-stages.sh one >"${tmp}/pipe" 2>/dev/null 3>&- &
  runner=$!
  sleep 1
  started="${SECONDS}"
  kill -s TERM "${runner}"
  wait "${runner}" || status=$?
  kill "${reader}" 2>/dev/null || true
  assert_equal "${status}" 143
  [[ $((SECONDS - started)) -lt 5 ]] || fail 'the runner waited for the reader'
}

# Prints what a stand-in for docker is given by the target or script that follows.
docker_arguments_stub() {
  # shellcheck disable=SC2016 # the dollar signs belong to the stand-in
  printf '#!/bin/sh\n[ "$1" = info ] || echo "docker-arguments: $*"\n' >"${tmp}/docker"
  chmod +x "${tmp}/docker"
}

@test "secrets-scan covers the commits since base_ref locally and the full history in CI and in ci-full" {
  docker_arguments_stub
  local base
  base="$(git rev-parse HEAD~1)" || skip "the checkout has no parent commit"
  run make --no-print-directory secrets-scan CI= DOCKER="${tmp}/docker" base_ref="${base}"
  assert_success
  assert_output --partial "--log-opts=${base}..HEAD"
  run make --no-print-directory secrets-scan CI=true DOCKER="${tmp}/docker" base_ref="${base}"
  assert_success
  assert_output --partial 'scanning the git history'
  refute_output --partial '--log-opts'
  # A stand-in named docker on the PATH, so that the doctor of ci-full still finds the real one behind it.
  # shellcheck disable=SC2016 # the dollar signs belong to the stand-in
  printf '#!/bin/sh\n[ "$1" = run ] || exec "%s" "$@"\necho "docker-arguments: $*"\n' "$(command -v docker)" >"${tmp}/docker"
  PATH="${tmp}:${PATH}" run make --no-print-directory ci-full CI= CI_STAGES=ci-preflight CI_PREFLIGHT_TARGETS=secrets-scan base_ref="${base}"
  assert_success
  assert_output --partial 'scanning the git history'
  refute_output --partial '--log-opts'
}

@test "secrets-scan.sh --since falls back to the full history when the range cannot be read" {
  docker_arguments_stub
  DOCKER="${tmp}/docker" GITLEAKS_IMAGE=stub run scripts/secrets-scan.sh --since HEAD
  assert_success
  assert_output --partial 'no commits since HEAD; skipping the git history'
  assert_output --partial 'scanning the working files'
  DOCKER="${tmp}/docker" GITLEAKS_IMAGE=stub run scripts/secrets-scan.sh --since no-such-ref
  assert_success
  assert_output --partial 'scanning the full git history'
  assert_output --regexp 'docker-arguments: .* git --config'
  # git rev-list fails after git merge-base succeeded.
  local real
  real="$(command -v git)"
  # shellcheck disable=SC2016 # the dollar signs belong to the stand-in
  printf '#!/bin/sh\n[ "$1" != rev-list ] || exit 128\nexec "%s" "$@"\n' "${real}" >"${tmp}/git"
  chmod +x "${tmp}/git"
  PATH="${tmp}:${PATH}" DOCKER="${tmp}/docker" GITLEAKS_IMAGE=stub run scripts/secrets-scan.sh --since HEAD
  assert_success
  assert_output --partial 'scanning the full git history'
  assert_output --regexp 'docker-arguments: .* git --config'
}

@test "build-prod-image uses thin LTO only for a standalone local build" {
  docker_arguments_stub
  local thin='--build-arg RELEASE_LTO=thin --build-arg RELEASE_CODEGEN_UNITS=16'
  # The CI job of this group sets BUILD_IMAGE=0, under which the target builds nothing.
  export BUILD_IMAGE=1
  run make --no-print-directory build-prod-image CI= DOCKER="${tmp}/docker"
  assert_success
  assert_output --partial "${thin}"
  local arguments
  for arguments in 'build-prod-image CI=true' 'build-prod-image CI= IMAGE_PROFILE=release' \
    'ci-delivery CI= CI_DELIVERY_TARGETS=build-prod-image'; do
    # shellcheck disable=SC2086 # the target and the variables are separate words
    run make --no-print-directory ${arguments} DOCKER="${tmp}/docker"
    assert_success
    assert_output --partial 'docker-arguments: build --target prod'
    refute_output --partial 'RELEASE_LTO'
  done
}

@test "a gate added to a stage variable is run by that stage and one removed from it is not" {
  printf 'CI_DELIVERY_TARGETS := service-checks added-gate\nCI_PREFLIGHT_TARGETS := lint-repo\n' >"${tmp}/stages.mk"
  run make -n -f Makefile -f "${tmp}/stages.mk" ci-delivery
  assert_success
  assert_output --partial 'make --no-print-directory added-gate'
  run make -n -f Makefile -f "${tmp}/stages.mk" ci-preflight
  assert_success
  assert_output 'make --no-print-directory lint-repo'
}

@test "a failing gate stops its stage before the next gate" {
  # The nested makes of a stage do not see a second -f file, so the gates live in the service fragment of a copy.
  mkdir -p "${tmp}/make"
  cp Makefile "${tmp}/"
  cp make/gates.mk make/tool-versions.mk "${tmp}/make/"
  printf 'CI_DELIVERY_TARGETS := first second\nfirst:\n\t@echo first-ran; exit 1\nsecond:\n\t@echo second-ran\n' >"${tmp}/make/service.mk"
  run make -C "${tmp}" --no-print-directory ci-delivery
  assert_failure
  assert_output --partial 'first-ran'
  refute_output --partial 'second-ran'
  # The same stage with a passing first gate runs both.
  printf 'CI_DELIVERY_TARGETS := first second\nfirst:\n\t@echo first-ran\nsecond:\n\t@echo second-ran\n' >"${tmp}/make/service.mk"
  run make -C "${tmp}" --no-print-directory ci-delivery
  assert_success
  assert_output --partial 'second-ran'
}

@test "make ci-full CI_STAGES=help prints the success line" {
  run make --no-print-directory ci-full CI_STAGES=help
  assert_success
  assert_line 'CI checks successfully passed!'
  assert_output --partial 'Usage:'
}

@test "make purge removes a planted report and keeps target/debug" {
  # The recipe runs in a copy of the build files, so that no report of a developer is deleted.
  mkdir -p "${tmp}/target/debug" "${tmp}/target/reports/planted"
  : >"${tmp}/target/debug/kept"
  : >"${tmp}/target/reports/planted/report.txt"
  cp -r Makefile make "${tmp}/"
  run make --no-print-directory -C "${tmp}" purge
  assert_success
  assert_file_not_exists "${tmp}/target/reports/planted/report.txt"
  assert_dir_not_exists "${tmp}/target/reports"
  assert_file_exists "${tmp}/target/debug/kept"
}

@test "scripts/doctor.sh checks the make named by MAKE_COMMAND, not the one on PATH" {
  local outdated
  outdated='[OUTDATED] make: found 3.81, need 4.0; needed by every target; install GNU Make 4.0 or newer (on macOS: brew'
  outdated+=" install make, then run gmake or put \$(brew --prefix)/opt/make/libexec/gnubin first on PATH)"
  mkdir -p "${tmp}/bin"
  printf '#!/bin/sh\necho "GNU Make 3.81"\n' >"${tmp}/bin/make"
  printf '#!/bin/sh\necho "GNU Make 3.81"\n' >"${tmp}/bin/oldmake"
  printf '#!/bin/sh\necho "GNU Make 4.3"\n' >"${tmp}/bin/gmake"
  chmod +x "${tmp}/bin/make" "${tmp}/bin/oldmake" "${tmp}/bin/gmake"
  # An old `make` first on PATH, the GNU Make that runs the doctor named by the Makefile: the doctor accepts it.
  PATH="${tmp}/bin:${PATH}" MAKE_COMMAND="${tmp}/bin/gmake" run scripts/doctor.sh
  assert_success
  assert_line '[OK] make 4.3'
  # The same old make named explicitly is reported with its targets and the macOS hint.
  MAKE_COMMAND="${tmp}/bin/oldmake" run scripts/doctor.sh
  assert_failure 1
  assert_line "${outdated}"
  # Without the variable the make on PATH is checked.
  PATH="${tmp}/bin:${PATH}" run scripts/doctor.sh
  assert_failure 1
  assert_line "${outdated}"
  MAKE_COMMAND="${tmp}/bin/missing" run scripts/doctor.sh
  assert_failure 1
  assert_line --partial '[MISSING] make: needed by every target; install GNU Make 4.0 or newer (on macOS: brew install make'
  assert_line --partial 'libexec/gnubin first on PATH)'
}

@test "the doctor and bootstrap recipes hand the running make to the doctor, and a dry run does not run it" {
  run make -n doctor
  assert_success
  assert_output 'MAKE_COMMAND="make" scripts/doctor.sh'
  run make -n bootstrap RUN_IN_CONTAINER=1
  assert_success
  assert_line 'MAKE_COMMAND="make" scripts/doctor.sh --prerequisites'
  assert_line 'MAKE_COMMAND="make" scripts/doctor.sh'
  refute_output --partial '[OK]'
}

@test "scripts/doctor.sh with a reduced PATH exits 1 and reports the missing cargo" {
  local tool path
  mkdir -p "${tmp}/bin"
  for tool in bash sed grep head sort uname tr dirname cat; do
    path="$(command -v "${tool}")"
    ln -s "${path}" "${tmp}/bin/${tool}"
  done
  run env -i PATH="${tmp}/bin" HOME="${tmp}" "$(command -v bash)" scripts/doctor.sh
  assert_failure 1
  assert_line --partial '[MISSING] cargo:'
}

@test "make ci-full with a planted protected change fails without the success line" {
  require_command cargo
  printf '\n# planted by a Bats test\n' >"${tmp}/comment.txt"
  plant_append clippy.toml "${tmp}/comment.txt"
  # A second stage follows the failing one: make ci-full must stop at the failure and never start it.
  run make --no-print-directory ci-full CI_STAGES='validate-configuration help' base_ref=HEAD
  assert_failure
  assert_output --partial 'Modification of locked configuration file is not allowed: clippy.toml'
  refute_output --partial 'CI checks successfully passed!'
  refute_output --partial 'Usage:'
}

@test "scripts/doctor.sh reports a toolchain that is not installed as missing" {
  local channel
  channel="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\(.*\)"/\1/p' rust-toolchain.toml | head -n 1)"
  [[ -n "${channel}" ]]
  mkdir -p "${tmp}/bin"
  printf '#!/bin/sh\necho "rustup 1.28.2 (e4f3ad6f8 2025-04-28)"\n' >"${tmp}/bin/rustup"
  printf '#!/bin/sh\nexit 0\n' >"${tmp}/bin/cargo"
  # What rustup prints through the rustc proxy when the pinned toolchain is not installed: the text names the channel.
  printf '#!/bin/sh\necho "error: toolchain '"'"'%s-x86_64-unknown-linux-gnu'"'"' is not installed" >&2\nexit 1\n' "${channel}" >"${tmp}/bin/rustc"
  chmod +x "${tmp}/bin/rustup" "${tmp}/bin/cargo" "${tmp}/bin/rustc"
  # The container mode of the caller (RUN_IN_CONTAINER=1) would skip the toolchain check; the test is about the host.
  PATH="${tmp}/bin:${PATH}" RUN_IN_CONTAINER='' run scripts/doctor.sh --prerequisites
  assert_failure 1
  assert_line "[MISSING] toolchain ${channel}: needed by every cargo target; run: rustup toolchain install ${channel}"
  refute_output --partial '[OK] cargo, toolchain'
  # The same stand-ins with a rustc that answers: the toolchain is reported as installed.
  printf '#!/bin/sh\necho "rustc %s (00000000 2026-01-01)"\n' "${channel}" >"${tmp}/bin/rustc"
  PATH="${tmp}/bin:${PATH}" RUN_IN_CONTAINER='' run scripts/doctor.sh --prerequisites
  assert_line "[OK] cargo, toolchain ${channel}"
  refute_output --partial '[MISSING] toolchain'
}

@test "doctor: an installed toolchain that differs from the pin is reported with its targets and the install command" {
  local channel
  channel="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\(.*\)"/\1/p' rust-toolchain.toml | head -n 1)"
  [[ -n "${channel}" ]]
  [[ "${channel}" != 1.0.0 ]]
  mkdir -p "${tmp}/bin"
  printf '#!/bin/sh\necho "rustup 1.28.2 (e4f3ad6f8 2025-04-28)"\n' >"${tmp}/bin/rustup"
  printf '#!/bin/sh\nexit 0\n' >"${tmp}/bin/cargo"
  # A rustc that answers with another version than the pin (an override, or a rustc that is no rustup proxy).
  printf '#!/bin/sh\necho "rustc 1.0.0 (00000000 2015-05-15)"\n' >"${tmp}/bin/rustc"
  chmod +x "${tmp}/bin/rustup" "${tmp}/bin/cargo" "${tmp}/bin/rustc"
  # The container mode of the caller (RUN_IN_CONTAINER=1) would skip the toolchain check; the test is about the host.
  PATH="${tmp}/bin:${PATH}" RUN_IN_CONTAINER='' run scripts/doctor.sh --prerequisites
  assert_failure 1
  assert_line "[OUTDATED] toolchain: found 1.0.0, need ${channel}; needed by every cargo target; run: rustup toolchain install ${channel}"
  refute_output --partial '[OK] cargo, toolchain'
  refute_output --partial '[MISSING] toolchain'
}

@test "scripts/doctor.sh checks cocogitto at the pinned version that make_release.bats needs" {
  local pinned
  pinned="$(pinned_value COCOGITTO_VERSION)"
  [[ -n "${pinned}" ]]
  mkdir -p "${tmp}/bin"
  # Stand-ins first on PATH: cargo exists (the cargo tools are checked only then) and cog prints another version.
  printf '#!/bin/sh\nexit 0\n' >"${tmp}/bin/cargo"
  printf '#!/bin/sh\necho "cog 6.5.0"\n' >"${tmp}/bin/cog"
  chmod +x "${tmp}/bin/cargo" "${tmp}/bin/cog"
  # The container mode of the caller (RUN_IN_CONTAINER=1) would skip the cargo tools; the test is about the host.
  PATH="${tmp}/bin:${PATH}" RUN_IN_CONTAINER='' run scripts/doctor.sh
  assert_failure 1
  assert_line "[OUTDATED] cocogitto: found 6.5.0, need ${pinned}; needed by bats (make_release.bats); run: make install"
  printf '#!/bin/sh\necho "cog %s"\n' "${pinned}" >"${tmp}/bin/cog"
  PATH="${tmp}/bin:${PATH}" RUN_IN_CONTAINER='' run scripts/doctor.sh
  assert_line "[OK] cocogitto ${pinned}"
  refute_output --partial '] cocogitto: '
}

# Prints every call of host jq, python3 or python in the given Bats files that stands in a chunk (a test or a
# function) without `require_command <tool>`, as <file>:<line>: <text>: the suite must run on a host with the
# documented prerequisites only (NFR37), and JSON is read with json_query of the helper instead. A call is the
# name after any character that cannot be part of a name (a blank, an operator, a quote as in bash -c 'jq ...', a
# backquote or a path as in /usr/bin/jq) and before a blank, the end of the line, `)`, `;`, `|`, `&`, a quote or
# a backquote (`$(... | jq)`, `jq;`). The names end the list with a comma, so the list itself is no call.
host_tool_calls() {
  awk '
    function flush(   i) {
      for (i = 1; i <= n; i++) if (!(pending_tool[i] in guarded)) print pending_where[i]
      n = 0
      split("", guarded)
    }
    BEGIN { count = split("jq,python3,python,", tool, ",") - 1 }
    FNR == 1 { flush() }
    /^@test / || /^[A-Za-z_][A-Za-z0-9_]*\(\)[[:space:]]*\{/ { flush(); next }
    /^[[:space:]]*#/ { next }
    {
      for (t = 1; t <= count; t++) {
        if (index($0, "require_command " tool[t]) > 0) {
          guarded[tool[t]] = 1
        } else if ($0 ~ ("(^|[^[:alnum:]_.-])" tool[t] "([[:space:]);|&\047\042\140]|$)")) {
          n++
          pending_tool[n] = tool[t]
          pending_where[n] = FILENAME ":" FNR ": " $0
        }
      }
    }
    END { flush() }
  ' "$@"
}

@test "no Bats file calls host jq or python3 outside a test guarded by require_command" {
  run host_tool_calls tests/CLI/bats/*.bats tests/CLI/bats/*.bash
  assert_success
  assert_output ''
}

@test "the scan for host jq and python3 reports every call form of its synthetic cases and nothing else" {
  local fixture=tests/CLI/bats/fixtures/host_tool_calls.bats.txt expected
  # The lines that must be reported end with the marker `# call`; every other line must not be reported.
  expected="$(grep -n ' # call$' "${fixture}" | sed "s|^\([0-9]*\):|${fixture}:\1: |")"
  [[ "$(grep -c ' # call$' "${fixture}")" -ge 12 ]]
  run host_tool_calls "${fixture}"
  assert_success
  assert_output "${expected}"
}

# --- the assistant hook -------------------------------------------------------------------------------------------

@test "the assistant hook allows an unprotected path" {
  require_command jq
  require_command cargo
  run_hook pre "${REPO_ROOT}/README.md"
  assert_success
  refute_output --partial 'Protected quality configuration'
}

@test "the assistant hook allows a protected path with ALLOW_PROTECTED_CONFIG_EDIT=1" {
  require_command jq
  ALLOW_PROTECTED_CONFIG_EDIT=1 run_hook pre "${REPO_ROOT}/clippy.toml"
  assert_success
  assert_output --partial 'ALLOW_PROTECTED_CONFIG_EDIT=1 is set'
}

@test "the assistant hook allows the edit of a dependency line in the root Cargo.toml" {
  require_command jq
  require_command cargo
  run_hook pre "${REPO_ROOT}/Cargo.toml"
  assert_success
  sed 's/^\(serde_json = "\)[^"]*"$/\1>=0.0.1"/' Cargo.toml >"${tmp}/edited.toml"
  run ! cmp -s Cargo.toml "${tmp}/edited.toml"
  plant_replace Cargo.toml "${tmp}/edited.toml"
  run_hook post "${REPO_ROOT}/Cargo.toml"
  assert_success
  assert_file_contains Cargo.toml '^serde_json = ">=0.0.1"$'
}

@test "the assistant hook refuses an edit of clippy.toml before it happens" {
  require_command jq
  require_command cargo
  run_hook pre "${REPO_ROOT}/clippy.toml"
  assert_failure 2
  assert_output --partial 'Protected quality configuration: clippy.toml.'
  assert_output --partial 'ALLOW_PROTECTED_CONFIG_EDIT=1'
}

@test "the assistant hook undoes the edit of a lint level in the root Cargo.toml" {
  require_command jq
  require_command cargo
  run_hook pre "${REPO_ROOT}/Cargo.toml"
  assert_success
  sed 's/^unwrap_used = "warn"/unwrap_used = "allow"/' Cargo.toml >"${tmp}/edited.toml"
  run ! cmp -s Cargo.toml "${tmp}/edited.toml"
  plant_replace Cargo.toml "${tmp}/edited.toml"
  assert_file_contains Cargo.toml '^unwrap_used = "allow"'
  run_hook post "${REPO_ROOT}/Cargo.toml"
  assert_failure 2
  assert_output --partial 'The edit was undone'
  assert_output --partial 'Protected quality configuration: Cargo.toml.'
  assert_file_contains Cargo.toml '^unwrap_used = "warn"'
  run git diff --quiet -- Cargo.toml
  assert_success
}

# --- scripts/with-env.sh ---------------------------------------------------------------------------------------------

# The names of tests/CLI/bats/fixtures/shared_env_forms.env.txt, in file order: the forms that the service (dotenvy),
# Docker Compose and with-env.sh must read the same way.
SHARED_FORMS=(PLAIN DOUBLE SINGLE COMMENTED HASH ESCAPES REFERENCES EMPTY)

@test "with-env.sh strips quotes and inline comments like the service and Compose do" {
  run scripts/with-env.sh "${BATS_TEST_DIRNAME}/fixtures/shared_env_forms.env.txt" -- printenv "${SHARED_FORMS[@]}"
  assert_success
  assert_equal "${output}" "$(cat "${BATS_TEST_DIRNAME}/fixtures/shared_env_forms.expected.txt")"
}

@test "with-env.sh reads the shared forms to the values Docker Compose reads" {
  require_command docker
  require_command jq
  local name expected
  printf '%s\n' 'services:' '  probe:' '    image: scratch' '    environment:' >"${tmp}/compose.yml"
  for name in "${SHARED_FORMS[@]}"; do
    printf '      %s: "%s"\n' "${name}" "\${${name}}" >>"${tmp}/compose.yml"
  done
  run docker compose -f "${tmp}/compose.yml" --env-file "${BATS_TEST_DIRNAME}/fixtures/shared_env_forms.env.txt" config --format json
  assert_success
  # Compose prints a literal dollar sign as two.
  expected="$(jq -r --argjson names "$(printf '%s\n' "${SHARED_FORMS[@]}" | jq -R . | jq -s .)" \
    '.services.probe.environment as $e | $names[] | $e[.] | gsub("[$][$]"; "$")' <<<"${output}")"
  assert_equal "${expected}" "$(cat "${BATS_TEST_DIRNAME}/fixtures/shared_env_forms.expected.txt")"
}

@test "with-env.sh never changes a variable of the caller, quoted or not" {
  printf '%s\n' 'KEPT="from the file"' 'OTHER=file' >"${tmp}/caller.env"
  KEPT=caller run scripts/with-env.sh "${tmp}/caller.env" -- printenv KEPT OTHER
  assert_success
  assert_output "caller"$'\n'"file"
}

@test "with-env.sh refuses the forms that dotenvy and Compose read differently, with status 2 and the line" {
  local line
  while IFS= read -r line; do
    printf '%s\n' "${line}" >"${tmp}/bad.env"
    run scripts/with-env.sh "${tmp}/bad.env" -- true
    assert_failure 2
    assert_output --partial "with-env.sh: invalid"
    assert_output --partial "${line}"
  done <"${BATS_TEST_DIRNAME}/fixtures/refused_env_lines.txt"
}

# --- G16: the negative test of the Bats gate ------------------------------------------------------------------------

@test "G16: make bats fails on a copy of the failing fixture suite" {
  require_docker
  cp tests/CLI/bats/fixtures/failing_suite/failing.bats.txt "${tmp}/failing.bats"
  # BATS_ARGS needs no explicit empty value: _common_setup removes the variables of the outer `make bats` call.
  run make --no-print-directory bats BATS_PATH="${tmp}"
  assert_failure
  assert_output --partial 'not ok 1 a planted failure is reported'
}

# --- the harness itself ------------------------------------------------------------------------------------------------

@test "restore_planted restores appended, replaced, kept and new files, and repairs a leftover" {
  local original_cargo_lock
  original_cargo_lock="$(git hash-object Cargo.lock)"
  printf '\n# planted\n' >"${tmp}/fixture.txt"
  plant_append clippy.toml "${tmp}/fixture.txt"
  plant_replace rustfmt.toml "${tmp}/fixture.txt"
  plant_keep Cargo.lock
  printf 'rewritten by a tool\n' >Cargo.lock
  plant_new tests/CLI/bats/planted-dir/planted.txt "${tmp}/fixture.txt"
  assert_file_exists tests/CLI/bats/planted-dir/planted.txt
  run git status --porcelain -- clippy.toml rustfmt.toml Cargo.lock
  assert_output --partial 'clippy.toml'
  assert_file_exists target/bats-restore/manifest
  # A second plant of the same file keeps the first backup.
  plant_append clippy.toml "${tmp}/fixture.txt"
  # The next test of an interrupted run starts with _common_setup, which repairs the tree.
  _common_setup
  assert_file_not_exists tests/CLI/bats/planted-dir/planted.txt
  assert_dir_not_exists tests/CLI/bats/planted-dir
  assert_dir_not_exists target/bats-restore
  assert_equal "$(git hash-object Cargo.lock)" "${original_cargo_lock}"
  run git status --porcelain -- clippy.toml rustfmt.toml Cargo.lock
  assert_output ''
}

@test "restore_planted keeps the mode of a restored file and gives it a new modification time" {
  printf '# planted\n' >"${tmp}/fixture.txt"
  assert_file_executable scripts/doctor.sh
  plant_replace scripts/doctor.sh "${tmp}/fixture.txt"
  chmod 644 scripts/doctor.sh
  touch -t 200001010000 scripts/doctor.sh "$(_restore_dir)/files/0"
  touch "${tmp}/marker"
  sleep 1
  restore_planted
  assert_file_executable scripts/doctor.sh
  run git status --porcelain -- scripts/doctor.sh
  assert_output ''
  run find scripts/doctor.sh -newer "${tmp}/marker"
  assert_output 'scripts/doctor.sh'
}

@test "restore_planted removes a planted tree and unstages a planted index entry" {
  printf '\n# planted\n' >"${tmp}/fixture.txt"
  plant_tree crates/bats-tree-probe
  mkdir -p crates/bats-tree-probe/nested
  : >crates/bats-tree-probe/nested/file
  plant_append clippy.toml "${tmp}/fixture.txt"
  plant_index clippy.toml
  git add -- clippy.toml
  run git diff --cached --name-only -- clippy.toml
  assert_output 'clippy.toml'
  # The next test of an interrupted run starts with _common_setup, which repairs the tree and the index.
  _common_setup
  assert_dir_not_exists crates/bats-tree-probe
  run git diff --cached --name-only -- clippy.toml
  assert_output ''
  run git status --porcelain -- clippy.toml crates/bats-tree-probe
  assert_output ''
}

@test "plant_tree leaves a directory that existed before the plant alone" {
  plant_tree crates
  assert_file_not_exists target/bats-restore/manifest
  assert_dir_exists crates
}

@test "outer make variables do not reach the nested makes of the tests, the settings of the caller do" {
  # The probe prints what a nested make sees. `make bats X=y` exports X and also puts it into MAKEFLAGS, which
  # is how the hosted job and a developer start the suite; the same pair is built here by hand.
  cat >"${tmp}/probe.mk" <<'PROBE'
.RECIPEPREFIX = >
probe:
> @printf 'outer: BATS_ARGS=[%s] BATS_PATH=[%s] CI_STAGES=[%s] DEPS=[%s] base_ref=[%s]\n' "$(BATS_ARGS)" "$(BATS_PATH)" "$(CI_STAGES)" "$(DEPS)" "$(base_ref)"
> @printf 'kept: BUILD_IMAGE=[%s] DOCKER=[%s] DOCKER_COMPOSE=[%s] APP_IMAGE=[%s] DEV_IMAGE=[%s] LOAD_TEST_PROJECT=[%s]\n' "$(BUILD_IMAGE)" "$(DOCKER)" "$(DOCKER_COMPOSE)" "$(APP_IMAGE)" "$(DEV_IMAGE)" "$(LOAD_TEST_PROJECT)"
> @printf 'kept: COMPOSE_PROJECT_NAME=[%s] RUN_IN_CONTAINER=[%s] DB_PORT=[%s] VALKEY_PORT=[%s]\n' "$(COMPOSE_PROJECT_NAME)" "$(RUN_IN_CONTAINER)" "$$DB_PORT" "$$VALKEY_PORT"
> @printf 'flags: [%s] level=[%s]\n' "$(findstring CI_STAGES,$(MAKEFLAGS))" "$(MAKELEVEL)"
PROBE
  run env MAKEFLAGS=' -- BATS_ARGS=--filter-tags=none CI_STAGES=help BUILD_IMAGE=0' MAKELEVEL=1 \
    BATS_ARGS=--filter-tags=none BATS_PATH=/nonexistent CI_STAGES=help DEPS=x base_ref=nowhere \
    BUILD_IMAGE=0 DOCKER=/nonexistent/docker DOCKER_COMPOSE='nonexistent compose' APP_IMAGE=a:b DEV_IMAGE=c:d \
    LOAD_TEST_PROJECT=lp COMPOSE_PROJECT_NAME=cpn DB_PORT=1111 VALKEY_PORT=2222 RUN_IN_CONTAINER=1 \
    bash -c "source tests/CLI/bats/test_helper.bash && isolate_make_environment && make --no-print-directory -f Makefile -f \"\$1\" probe" \
    _ "${tmp}/probe.mk"
  assert_success
  assert_line 'outer: BATS_ARGS=[] BATS_PATH=[tests/CLI/bats] CI_STAGES=[ci-preflight ci-static-analysis ci-tests ci-contracts ci-delivery] DEPS=[database valkey kafka kafka-init mailpit minio minio-init flags] base_ref=[origin/main]'
  assert_line 'kept: BUILD_IMAGE=[0] DOCKER=[/nonexistent/docker] DOCKER_COMPOSE=[nonexistent compose] APP_IMAGE=[a:b] DEV_IMAGE=[c:d] LOAD_TEST_PROJECT=[lp]'
  assert_line 'kept: COMPOSE_PROJECT_NAME=[cpn] RUN_IN_CONTAINER=[1] DB_PORT=[1111] VALKEY_PORT=[2222]'
  assert_line 'flags: [] level=[0]'
}

@test "the permission policy of the assistant denies every spelling that skips the git hooks" {
  require_command jq
  local entry
  for entry in 'Bash(git commit --no-verify:*)' 'Bash(git commit -n:*)' 'Bash(git push --no-verify:*)' \
    'Bash(git -c core.hooksPath:*)' 'Bash(git config core.hooksPath:*)' 'Bash(git push --force:*)' 'Bash(git push -f:*)'; do
    run jq -e --arg entry "${entry}" '.permissions.deny | index($entry) != null' .claude/settings.json
    assert_success
  done
  # A denied spelling must not also be allowed or only asked about.
  run jq -r '[.permissions.allow[], .permissions.ask[]] | map(select(test("^Bash\\(git (commit|push|-c|config)"))) | .[]' .claude/settings.json
  assert_output ''
}

@test "every target of make ci-list runs without a prompt" {
  require_command jq
  local target missing=''
  run make --no-print-directory ci-list
  assert_success
  [[ -n "${output}" ]]
  # FR111: the assistant runs each gate of the verification list without a prompt.
  for target in ${output}; do
    jq -e --arg entry "Bash(make ${target})" '.permissions.allow | index($entry) != null' .claude/settings.json >/dev/null \
      || missing+=" ${target}"
  done
  assert_equal "${missing}" ''
}

@test "require_command skips with a reason" {
  run bash -c 'source tests/CLI/bats/test_helper.bash; skip() { echo "skipped: $*"; return 0; }; require_command no-such-command-anywhere'
  assert_output 'skipped: the command '"'"'no-such-command-anywhere'"'"' is required'
  run bash -c 'source tests/CLI/bats/test_helper.bash; skip() { echo "skipped: $*"; return 0; }; DOCKER=/nonexistent require_docker'
  assert_output 'skipped: a reachable container engine (docker) is required'
}
