#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

SCRIPT="scripts/check-line-coverage.sh"

setup() {
  OUTPUT_FILE="$(mktemp)"
}

teardown() {
  rm -f "$OUTPUT_FILE"
}

write_summary() {
  printf 'Code Coverage Report:\n  2026-01-01 00:00:00\n\n Summary:\n  Classes: 100.00%% (10/10)\n  Methods: 100.00%% (20/20)\n  Lines:   %s (%s)\n' "$1" "$2" > "$OUTPUT_FILE"
}

@test "coverage gate passes at 100.00% line coverage" {
  write_summary "100.00%" "500/500"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_success
  assert_output --partial "COVERAGE SUCCESS: Line coverage is 100.00%"
}

@test "coverage gate fails when a single line is uncovered" {
  write_summary "99.98%" "4999/5000"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "COVERAGE FAILURE: Line coverage is 99.98%, but 100% is required"
}

@test "coverage gate fails when coverage cannot be parsed" {
  printf 'OK (10 tests, 20 assertions)\n' > "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "Could not parse coverage from output"
}

@test "coverage gate fails on PHPUnit FAILURES even at 100% coverage" {
  write_summary "100.00%" "500/500"
  printf 'FAILURES!\nTests: 3, Assertions: 3, Failures: 1.\n' >> "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "TEST FAILURE"
}

@test "coverage gate fails on PHPUnit ERRORS even at 100% coverage" {
  write_summary "100.00%" "500/500"
  printf 'ERRORS!\nTests: 3, Assertions: 3, Errors: 1.\n' >> "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "TEST FAILURE"
}

@test "coverage gate parses ANSI colored output" {
  printf '  Classes: \033[0;32m100.00%%\033[0m (10/10)\n  Lines:   \033[0;32m100.00%%\033[0m (500/500)\n' > "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_success
  assert_output --partial "Line coverage is 100.00%"
}

@test "coverage gate fails on ANSI colored output below 100%" {
  printf '  Lines:   \033[0;31m99.50%%\033[0m (995/1000)\n' > "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "COVERAGE FAILURE"
}

@test "coverage gate labels the suite in its messages" {
  write_summary "99.00%" "99/100"

  run "$SCRIPT" "$OUTPUT_FILE" "Memory suite"

  assert_failure
  assert_output --partial "Memory suite line coverage is 99.00%"
}

@test "coverage gate fails when the output file is missing" {
  run "$SCRIPT" "$OUTPUT_FILE.missing"

  assert_failure
}

@test "coverage gate fails when the rounded percentage is 100.00% but a line is uncovered" {
  write_summary "100.00%" "19999/20000"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "COVERAGE FAILURE"
  assert_output --partial "19999/20000"
}

@test "coverage gate fails when the Lines row has no covered/total counts" {
  printf '  Lines:   100.00%%\n' > "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "Could not parse coverage from output"
}

@test "coverage gate fails when there are zero executable lines" {
  write_summary "100.00%" "0/0"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "Could not parse coverage from output"
}

@test "coverage gate fails on FAILURES followed by a large trailing report (no SIGPIPE false pass)" {
  write_summary "100.00%" "500/500"
  printf 'FAILURES!\nTests: 3, Assertions: 3, Failures: 1.\n' >> "$OUTPUT_FILE"
  yes 'trailing report line padding padding padding' | head -n 200000 >> "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_failure
  assert_output --partial "TEST FAILURE"
}

@test "coverage gate passes with a large report before and after a valid 100% row" {
  yes 'leading report line padding padding padding' | head -n 200000 > "$OUTPUT_FILE"
  printf '  Lines:   100.00%% (500/500)\n' >> "$OUTPUT_FILE"
  yes 'trailing report line padding padding padding' | head -n 200000 >> "$OUTPUT_FILE"

  run "$SCRIPT" "$OUTPUT_FILE"

  assert_success
  assert_output --partial "COVERAGE SUCCESS: Line coverage is 100.00%"
}
