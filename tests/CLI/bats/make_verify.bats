#!/usr/bin/env bats
# bats file_tags=repository
# `make verify-deployed` and deploy/verify/readonly.sh: the checks of a deployed service.

load test_helper

setup() {
  _common_setup
  stubs="${BATS_TEST_TMPDIR}/bin"
  calls="${BATS_TEST_TMPDIR}/calls"
  mkdir -p "${stubs}"
  : >"${calls}"
  # shellcheck disable=SC2016 # the stub expands this when it runs
  printf '#!/bin/sh\necho "curl $*" >>"%s"\nprintf "%%s" "${STUB_STATUS:-200}"\n' "${calls}" >"${stubs}/curl"
  # shellcheck disable=SC2016 # the stub expands this when it runs
  printf '#!/bin/sh\necho "docker $*" >>"%s"\ncase "$*" in *"${STUB_FAIL:-no-such-lane}"*) exit 1 ;; esac\n' \
    "${calls}" >"${stubs}/docker"
  chmod +x "${stubs}/curl" "${stubs}/docker"
  export PATH="${stubs}:${PATH}" DOCKER="${stubs}/docker"
  # A tree of its own: deploy/verify/smoke/ belongs to a service, so the suite brings its paths.
  tree="${BATS_TEST_TMPDIR}/tree"
  mkdir -p "${tree}/deploy/verify/smoke" "${tree}/deploy/chart/files"
  cp deploy/verify/run.sh deploy/verify/readonly.sh "${tree}/deploy/verify/"
  : >"${tree}/deploy/chart/files/gate.js"
  printf '/one 200\n/two 200' >"${tree}/deploy/verify/smoke/paths.txt"
  export K6_IMAGE=k6-image SCHEMATHESIS_IMAGE=schemathesis-image SCHEMATHESIS_FLAGS='--checks all'
}

teardown() {
  restore_planted
}

@test "readonly.sh sends a GET and compares the status" {
  run deploy/verify/readonly.sh GET http://service.invalid/api/health 204
  assert_failure 1
  STUB_STATUS=204 run deploy/verify/readonly.sh GET http://service.invalid/api/health 204
  assert_success
}

@test "readonly.sh refuses a write method and sends nothing" {
  for method in POST PUT PATCH DELETE get; do
    run deploy/verify/readonly.sh "${method}" http://service.invalid/
    assert_failure 2
  done
  run cat "${calls}"
  refute_output
}

@test "readonly.sh refuses an address that is not http and sends nothing" {
  run deploy/verify/readonly.sh GET file:///etc/hostname
  assert_failure 2
  run cat "${calls}"
  refute_output
}

@test "make verify-deployed needs an address" {
  run make --no-print-directory verify-deployed
  assert_failure
  assert_output --partial "usage:"
}

@test "without --writes every lane only reads" {
  run "${tree}/deploy/verify/run.sh" http://service.invalid
  assert_success
  assert_output --partial "every lane passed"
  run cat "${calls}"
  assert_output --partial "http://service.invalid/two"
  assert_output --partial "WRITES=false"
  for method in POST PUT PATCH DELETE OPTIONS TRACE QUERY; do
    assert_output --partial "--exclude-method=${method}"
  done
}

@test "--writes lets k6 and Schemathesis write" {
  run "${tree}/deploy/verify/run.sh" http://service.invalid --writes
  assert_success
  run cat "${calls}"
  assert_output --partial "WRITES=true"
  refute_output --partial "--exclude-method"
}

@test "only WRITES=true on the command line of make asks for writes" {
  run make --no-print-directory verify-deployed VERIFY_URL=http://service.invalid WRITES=true
  run cat "${calls}"
  assert_output --partial "WRITES=true"
  : >"${calls}"
  for value in 'true false' truexxtrue xtrue TRUE ''; do
    : >"${calls}"
    run make --no-print-directory verify-deployed VERIFY_URL=http://service.invalid "WRITES=${value}"
    run cat "${calls}"
    assert_output --partial "WRITES=false"
  done
  : >"${calls}"
  WRITES=true run make --no-print-directory verify-deployed VERIFY_URL=http://service.invalid
  run cat "${calls}"
  assert_output --partial "WRITES=false"
}

@test "make passes Schemathesis the flags of its gate" {
  flags="$(sed -n -E 's/^SCHEMATHESIS_FLAGS[[:space:]]*=[[:space:]]*//p' make/gates.mk)"
  run make --no-print-directory verify-deployed VERIFY_URL=http://service.invalid
  run grep -F -- "${flags}" "${calls}"
  assert_success
}

@test "a failed lane is named and the others still run" {
  STUB_FAIL=gate.js run "${tree}/deploy/verify/run.sh" http://service.invalid
  assert_failure 1
  assert_output --partial "failed lanes: smoke"
  assert_output --partial "lane schemathesis"
}

@test "a red read or schemathesis lane is named" {
  STUB_STATUS=500 STUB_FAIL=/data/spec.yaml run "${tree}/deploy/verify/run.sh" http://service.invalid
  assert_failure 1
  assert_output --partial "failed lanes: read schemathesis"
}

@test "a lane that cannot run fails and is named" {
  run env -u SCHEMATHESIS_IMAGE -u K6_IMAGE "${tree}/deploy/verify/run.sh" http://service.invalid
  assert_failure 1
  assert_output --partial "failed lanes: smoke schemathesis"
}
