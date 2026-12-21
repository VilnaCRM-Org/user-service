#!/usr/bin/env bash
# Run every scenario of tests/Load/scripts with the smoke profile.
#
# CI splits the run over parallel jobs: SMOKE_SHARD_COUNT=<n> SMOKE_SHARD_INDEX=<i> (1 <= i <= n) runs the scenarios
# whose position in the sorted list, counted from 1, leaves the remainder i-1 modulo n, so the shards are disjoint
# and together cover every scenario with the same profile and thresholds. Without either variable all of them run.
set -euo pipefail

LOAD_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

shard_count="${SMOKE_SHARD_COUNT:-1}"
shard_index="${SMOKE_SHARD_INDEX:-1}"
if ! [[ "${shard_count}" =~ ^[1-9][0-9]*$ && "${shard_index}" =~ ^[1-9][0-9]*$ ]] || ((shard_index > shard_count)); then
  echo "Error: SMOKE_SHARD_INDEX (${shard_index}) must be between 1 and SMOKE_SHARD_COUNT (${shard_count})." >&2
  exit 2
fi

scenarios="$("${LOAD_DIR}/get-load-test-scenarios.sh")"

if [[ -z "${scenarios}" ]]; then
  echo "Error: No load test scenarios found." >&2
  exit 1
fi

position=0
ran=0
for scenario in ${scenarios}; do
  position=$((position + 1))
  if ((position % shard_count != shard_index % shard_count)); then
    continue
  fi
  ran=$((ran + 1))
  "${LOAD_DIR}/execute-load-test.sh" "$scenario" true false false false smoke-
done

echo "Smoke shard ${shard_index}/${shard_count}: ${ran} of ${position} scenarios."
if ((ran == 0)); then
  echo "Error: this shard has no scenario." >&2
  exit 1
fi
