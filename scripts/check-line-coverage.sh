#!/usr/bin/env bash
# Fail unless the PHPUnit text-coverage output in <file> reports 100% line coverage.
# Usage: scripts/check-line-coverage.sh <phpunit-text-output-file> [label]

set -euo pipefail

output_file="${1:-}"
label="${2:-}"

if [ -z "$output_file" ] || [ ! -r "$output_file" ]; then
    echo "❌ ERROR: Usage: check-line-coverage.sh <phpunit-output-file> [label]" >&2
    exit 2
fi

if [ -n "$label" ]; then
    subject="$label line coverage"
    test_failure="Some $label tests failed"
else
    subject="Line coverage"
    test_failure="Some unit tests failed"
fi

clean_output="$(sed 's/\x1b\[[0-9;]*m//g' "$output_file")"

if grep -aE "FAILURES!|ERRORS!" >/dev/null <<<"$clean_output"; then
    echo "❌ TEST FAILURE: $test_failure"
    exit 1
fi

lines_row="$(awk '/^  Lines:/ { print; exit }' <<<"$clean_output")"
coverage="$(awk '{ sub(/%/, "", $2); print $2 }' <<<"$lines_row")"
counts="$(sed -nE 's/.*\(([0-9]+)\/([0-9]+)\).*/\1 \2/p' <<<"$lines_row")"
covered="${counts%% *}"
total="${counts##* }"

if ! grep -Eq '^[0-9]+(\.[0-9]+)?$' <<<"$coverage" || [ -z "$counts" ] || [ "$total" -eq 0 ]; then
    echo "❌ ERROR: Could not parse ${label:+$label }coverage from output"
    exit 1
fi

if [ "$covered" -ne "$total" ] || awk -v c="$coverage" 'BEGIN { exit !(c < 100) }'; then
    echo "❌ COVERAGE FAILURE: $subject is $coverage%, but 100% is required ($covered/$total lines covered). Please cover all lines of code and achieve the 100% code coverage"
    exit 1
fi

echo "✅ COVERAGE SUCCESS: $subject is $coverage%"
