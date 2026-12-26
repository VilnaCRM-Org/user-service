#!/usr/bin/env bash
# Size the mutation matrix of the `Tests` and `Scheduled verification` workflows (architecture-delivery.md DD-09).
#
# Usage: mutation-plan.sh >> "$GITHUB_OUTPUT"
# Reads EVENT_NAME, BASE_REF and MUTATION_WEEK. On a pull request it counts the mutants of the changed code
# (`scripts/mutation-diff.sh "origin/$BASE_REF" --list -- cargo mutants --workspace`), on any other event those of the
# whole scope (`cargo mutants --workspace --list`), and splits them into n shards, n being the count divided by 150
# rounded up, at least 1 and at most 8. On `schedule` and `workflow_dispatch`, the events of the weekly run, it
# splits the whole scope into n parts of at most 30 mutants instead and runs at most 24 of the parts, as a rotation by the calendar week: week w starts at part (24 * w) mod n and takes the parts
# that follow, going on at part 0 after the last one, so consecutive weeks cover consecutive parts and no part is
# skipped where the round starts again. With 24 parts or fewer every run takes all of them. A part is small enough
# for the 45 minutes of its job: about 6 minutes of set-up and baseline and up to 35 minutes for 30 heavy mutants. w
# is MUTATION_WEEK (a non-negative integer, for tests) or the number of weeks, starting on Monday (UTC), since the
# week of 1970-01-01; unlike the ISO week number it does not restart with the year. A change of the number of
# mutants moves the boundaries of the parts and the place of the rotation.
# Prints `count=<n>` and `shards=<JSON>`: one `{"index":k,"shard":"<p>/<n>"}` object per shard of this run;
# `shards=[]` for 0 mutants. `index` counts from 1 to at most 24 in the weekly run and 8 otherwise (it names the
# artifact and picks the shard that saves the Rust cache); `shard` is the value of `cargo mutants --shard`, whose
# first shard is 0.
# Run it at the root of the repository (the directory above scripts/).
# Exit status: 0; 2 the mutants could not be counted (a base ref that cannot be resolved, a missing variable) or
# MUTATION_WEEK is no non-negative integer.
set -euo pipefail

per_shard=150
max_shards=8
per_part=30
max_parts_per_run=24

fail() {
  echo "mutation-plan.sh: $1" >&2
  exit 2
}

[ -n "${EVENT_NAME-}" ] || fail "EVENT_NAME is not set"
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

if [ "$EVENT_NAME" = pull_request ]; then
  [ -n "${BASE_REF-}" ] || fail "BASE_REF is not set"
  output=$(scripts/mutation-diff.sh "origin/${BASE_REF}" --list -- cargo mutants --workspace) ||
    fail "the mutants of the diff against origin/${BASE_REF} could not be listed"
  # mutation-diff.sh prints the number of mutants; a diff without production Rust code may print only cargo-mutants'
  # "No mutants to filter".
  last=$(printf '%s\n' "$output" | awk 'NF { line = $0 } END { print line }')
  if [[ "$last" =~ ^[[:space:]]*([0-9]+)[[:space:]]*$ ]]; then
    count=${BASH_REMATCH[1]}
  elif [ -z "$last" ] || [[ "$output" == *"No mutants to filter"* ]]; then
    count=0
  else
    fail "unexpected output of scripts/mutation-diff.sh: ${last}"
  fi
else
  output=$(cargo mutants --workspace --list) || fail "the mutants could not be listed"
  count=$(printf '%s\n' "$output" | grep -c . || true)
fi

weekly=false
case "$EVENT_NAME" in
schedule | workflow_dispatch)
  weekly=true
  per_shard=$per_part
  max_shards=$max_parts_per_run
  ;;
esac
parts=$(((count + per_shard - 1) / per_shard))
[ "$weekly" = true ] || [ "$parts" -le "$max_shards" ] || parts=$max_shards

shard_count=$parts
first=0
if [ "$parts" -gt "$max_shards" ]; then
  shard_count=$max_shards
  # 1970-01-01 was a Thursday: the 3 days move the change of week to Monday 00:00 UTC.
  week=${MUTATION_WEEK:-$((($(date -u +%s) / 86400 + 3) / 7))}
  [[ "$week" =~ ^[0-9]{1,9}$ ]] || fail "MUTATION_WEEK is not a non-negative integer of at most 9 digits: ${week}"
  first=$((10#$week * max_shards % parts))
fi

shards='['
for ((index = 1; index <= shard_count; index++)); do
  [ "$index" -eq 1 ] || shards+=','
  shards+="{\"index\":${index},\"shard\":\"$(((first + index - 1) % parts))/${parts}\"}"
done
shards+=']'

echo "count=${count}"
echo "shards=${shards}"
