#!/usr/bin/env bash
# Size the mutation matrix of `scheduled.yml` (architecture-delivery.md DD-09).
#
# Usage: mutation-plan.sh >> "$GITHUB_OUTPUT"
# Reads EVENT_NAME, BASE_REF, MUTATION_NIGHT and PASSED_PARTS. On a pull request it counts the mutants of the changed
# code (`scripts/mutation-diff.sh "origin/$BASE_REF" --list -- cargo mutants --workspace`), on any other event those of
# the whole scope (`cargo mutants --workspace --list`), and splits them into n shards, n being the count divided by 150
# rounded up, at least 1 and at most 8. On `schedule` and `workflow_dispatch`, the events of scheduled.yml, it splits
# the whole scope into n parts of at most 30 mutants instead and runs at most 24 of the parts, as a rotation by the
# night: night d starts at part (24 * d) mod n and takes the parts that follow, going on at part 0 after the last one,
# so consecutive nights cover consecutive parts and no part is skipped where the round starts again. A part of
# PASSED_PARTS (`<p>/<n>` words, the parts that passed on this commit) is left out and the next one takes its place. A
# part is small enough for the 45 minutes of its job: about 6 minutes of set-up and baseline and up to 35 minutes for
# 30 heavy mutants. d is MUTATION_NIGHT (a non-negative integer, for tests) or the number of days since 1970-01-01
# 12:00 UTC: it changes at noon, so a night that starts after midnight keeps its number. A change of the number of
# mutants moves the boundaries of the parts and the place of the rotation, and no earlier part counts as passed.
# Prints `count=<n>` and `shards=<JSON>`: one `{"index":k,"shard":"<p>/<n>"}` object per shard of this run; `count=0`
# and `shards=[]` when there is no mutant or no part left. `index` counts from 1 to at most 24 in scheduled.yml and 8
# otherwise (it names the artifact and picks the shard that saves the Rust cache); `shard` is the value of
# `cargo mutants --shard`, whose first shard is 0.
# Run it at the root of the repository (the directory above scripts/).
# Exit status: 0; 2 the mutants could not be counted (a base ref that cannot be resolved, a missing variable) or
# MUTATION_NIGHT is no non-negative integer.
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

rotating=false
case "$EVENT_NAME" in
schedule | workflow_dispatch)
  rotating=true
  per_shard=$per_part
  max_shards=$max_parts_per_run
  ;;
esac
parts=$(((count + per_shard - 1) / per_shard))
[ "$rotating" = true ] || [ "$parts" -le "$max_shards" ] || parts=$max_shards

first=0
if [ "$parts" -gt "$max_shards" ]; then
  night=${MUTATION_NIGHT:-$((($(date -u +%s) - 43200) / 86400))}
  [[ "$night" =~ ^[0-9]{1,9}$ ]] || fail "MUTATION_NIGHT is not a non-negative integer of at most 9 digits: ${night}"
  first=$((10#$night * max_shards % parts))
fi

shards=''
index=0
for ((step = 0; step < parts && index < max_shards; step++)); do
  part="$(((first + step) % parts))/${parts}"
  [[ " ${PASSED_PARTS-} " != *" ${part} "* ]] || continue
  index=$((index + 1))
  shards+="${shards:+,}{\"index\":${index},\"shard\":\"${part}\"}"
done
[ "$index" -gt 0 ] || count=0

echo "count=${count}"
echo "shards=[${shards}]"
