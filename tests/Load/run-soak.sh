#!/usr/bin/env bash
# Soak: run each long-running flow of tests/Load/soak in rounds and prove that the memory of the service stays
# bounded.
#
# Every round runs the scenario for SOAK_DURATION seconds at SOAK_RPS requests per second (the `soak` object of
# config.json.dist is the default). After each round the resident memory of every target is sampled. The first
# SOAK_WARMUP_ROUNDS rounds only warm the caches and the allocator up; after them, the memory may not grow by more
# than SOAK_STEP_TOLERANCE_KB from one round to the next, nor by more than SOAK_TOTAL_TOLERANCE_KB over all the
# rounds that follow the warm-up.
#
# Growth is judged on a sample taken SOAK_SETTLE_SECONDS after a round. At 5 s a 19 MiB Argon2 buffer may still be
# held; after an idle minute only retained memory is left. The sample at 5 s is recorded for information.
#
# Each target also has a budget: its settled memory may never pass 80 % of the memory limit that its container has in
# test or in production, the smaller one (scripts/service/memory-budgets.py), the warm-up included. A flow that leaves
# the budget blocks the promotion (S14.13; publish.yml asks scripts/service/soak-check.py): raise the limit and its quota on purpose, or fix the memory.
#
# Usage: run-soak.sh [scenario...]            (default: every script of tests/Load/soak)
# Reads: SOAK_ROUNDS (6), SOAK_WARMUP_ROUNDS (2), SOAK_STEP_TOLERANCE_KB (8192), SOAK_TOTAL_TOLERANCE_KB (32768),
#   SOAK_SETTLE_SECONDS (60), SOAK_BUDGETS_KB (name=KiB pairs, instead of the budgets of the chart), SOAK_TARGETS (names of the processes to sample), SOAK_PIDS (name=pid pairs, to sample
#   processes of the host instead of containers), SOAK_RESULTS_FILE, and what run-soak-flow.sh reads.
# Targets are the compose services of the isolated project $LOAD_TEST_PROJECT (default targets: app, outbox-relay,
# mail-relay, consumer); their memory is read with `docker stats`.
# Exit status: 0 when every flow passed its thresholds and every target stayed within its tolerances; 1 on growth, a crossed
# budget or a failed run; 2 on usage errors.
set -euo pipefail

LOAD_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

rounds="${SOAK_ROUNDS:-6}"
warmup="${SOAK_WARMUP_ROUNDS:-2}"
step_tolerance_kb="${SOAK_STEP_TOLERANCE_KB:-8192}"
total_tolerance_kb="${SOAK_TOTAL_TOLERANCE_KB:-32768}"
settle="${SOAK_SETTLE_SECONDS:-60}"
early_settle=$(( settle < 5 ? settle : 5 ))
results_file="${SOAK_RESULTS_FILE:-${LOAD_DIR}/results/soak.csv}"
project="${LOAD_TEST_PROJECT:-}"

for value in "${rounds}" "${warmup}" "${step_tolerance_kb}" "${total_tolerance_kb}" "${settle}"; do
  [[ "${value}" =~ ^[0-9]+$ ]] || { echo "run-soak.sh: ${value} is not a non-negative integer." >&2; exit 2; }
done
(( rounds > warmup + 1 )) || { echo "run-soak.sh: SOAK_ROUNDS must exceed SOAK_WARMUP_ROUNDS by at least two." >&2; exit 2; }

if (( $# > 0 )); then
  scenarios=("$@")
else
  mapfile -t scenarios < <(find "${LOAD_DIR}/soak" -maxdepth 1 -type f -name '*.js' ! -name restartUnderLoad.js -exec basename {} .js \; | LC_ALL=C sort)
fi
(( ${#scenarios[@]} > 0 )) || { echo "run-soak.sh: no soak scenario found." >&2; exit 2; }

# The processes to sample: `name=pid` pairs of the host, or the compose services of the isolated project.
declare -a targets=()
if [[ -n "${SOAK_PIDS:-}" ]]; then
  read -r -a targets <<<"${SOAK_PIDS}"
else
  [[ -n "${project}" ]] || { echo "run-soak.sh: set LOAD_TEST_PROJECT or SOAK_PIDS." >&2; exit 2; }
  for service in ${SOAK_TARGETS:-app outbox-relay mail-relay consumer}; do
    targets+=("${service}=")
  done
fi

# The budgets of the targets: 80 % of the memory limits of the chart, by the name of the compose service.
declare -A budgets=()
budget_pairs="${SOAK_BUDGETS_KB:-}"
if [[ -z "${budget_pairs}" ]]; then
  budget_pairs="$(python3 "${LOAD_DIR}/../../scripts/service/memory-budgets.py")" \
    || { echo "run-soak.sh: could not read the memory limits of the chart." >&2; exit 2; }
fi
for pair in ${budget_pairs}; do
  [[ "${pair}" =~ ^[a-z-]+=[0-9]+$ ]] || { echo "run-soak.sh: ${pair} is not a name=KiB pair." >&2; exit 2; }
  budgets[${pair%%=*}]="${pair#*=}"
done

# Resident memory of a target in KiB.
sample_kb() {
  local name="${1%%=*}" pid="${1#*=}" usage
  if [[ -n "${pid}" ]]; then
    awk '/^VmRSS:/ { print $2 }' "/proc/${pid}/status"
    return
  fi
  usage="$(docker stats --no-stream --format '{{.MemUsage}}' "${project}-${name}-1" | awk '{ print $1 }')"
  awk -v usage="${usage}" 'BEGIN {
    value = usage + 0
    if (usage ~ /GiB$/) value *= 1048576; else if (usage ~ /MiB$/) value *= 1024; else if (usage ~ /KiB$/) value *= 1
    else if (usage ~ /B$/) value /= 1024
    printf "%d\n", value
  }'
}

mkdir -p "$(dirname "${results_file}")"
printf 'scenario,round,target,rss_kb,delta_from_previous_kb,delta_from_first_measured_kb,warmup,rss_at_5s_kb\n' >"${results_file}"

status=0
for scenario in "${scenarios[@]}"; do
  [[ -f "${LOAD_DIR}/soak/${scenario}.js" ]] || { echo "run-soak.sh: soak/${scenario}.js does not exist." >&2; exit 2; }
  declare -A previous=() first=() early=()
  echo "== soak ${scenario}: ${rounds} rounds, ${warmup} of warm-up"
  for (( round = 1; round <= rounds; round++ )); do
    if ! "${LOAD_DIR}/run-soak-flow.sh" "${scenario}"; then
      echo "run-soak.sh: ${scenario} crossed its thresholds in round ${round}." >&2
      status=1
    fi
    round_end="${SECONDS}"
    sleep "${early_settle}"
    for target in "${targets[@]}"; do
      early[${target%%=*}]="$(sample_kb "${target}")"
    done
    remaining=$(( round_end + settle - SECONDS ))
    if (( remaining > 0 )); then sleep "${remaining}"; fi
    for target in "${targets[@]}"; do
      name="${target%%=*}"
      rss="$(sample_kb "${target}")"
      is_warmup=false
      (( round <= warmup )) && is_warmup=true
      delta_previous=0
      [[ -n "${previous[${name}]:-}" ]] && delta_previous=$(( rss - previous[${name}] ))
      if [[ "${is_warmup}" == false && -z "${first[${name}]:-}" ]]; then
        first[${name}]="${rss}"
      fi
      delta_first=0
      [[ -n "${first[${name}]:-}" ]] && delta_first=$(( rss - first[${name}] ))
      printf '%s,%s,%s,%s,%s,%s,%s,%s\n' "${scenario}" "${round}" "${name}" "${rss}" "${delta_previous}" "${delta_first}" \
        "${is_warmup}" "${early[${name}]}" >>"${results_file}"
      echo "   round ${round} ${name}: ${rss} KiB, ${early[${name}]} KiB at ${early_settle} s (step ${delta_previous}, since the first measured round ${delta_first})"
      budget="${budgets[${name}]:-}"
      if [[ -z "${budget}" ]]; then
        echo "run-soak.sh: ${name} has no memory budget." >&2
        status=1
      elif (( rss > budget )); then
        echo "run-soak.sh: ${name} holds ${rss} KiB after round ${round} of ${scenario} (budget ${budget})." >&2
        status=1
      fi
      if [[ "${is_warmup}" == false ]]; then
        if (( delta_previous > step_tolerance_kb )); then
          echo "run-soak.sh: ${name} grew by ${delta_previous} KiB in round ${round} of ${scenario} (limit ${step_tolerance_kb})." >&2
          status=1
        fi
        if (( delta_first > total_tolerance_kb )); then
          echo "run-soak.sh: ${name} grew by ${delta_first} KiB over the rounds of ${scenario} (limit ${total_tolerance_kb})." >&2
          status=1
        fi
      fi
      previous[${name}]="${rss}"
    done
  done
  unset previous first early
done

(( status == 0 )) && echo "run-soak.sh: memory stayed bounded and within its budget; the samples are in ${results_file}."
exit "${status}"
