#!/usr/bin/env bash
# Run stages of `make ci` side by side (docs/adr/0009-make-execution-model.md, amendment).
#
# Usage: CI_JOBS=<n> MAKE_COMMAND=<make> scripts/run-ci-stages.sh <stage target>...
#
# At most CI_JOBS stages (default 2) run at a time. Each is a make of its own, started without -j, so the gates of a
# stage stay in order and cargo does not take its number of jobs from a jobserver of make. The output of a stage is
# printed as one block when it finishes. A failed stage does not stop the others; the last line names every failed one.
# An interrupt (Ctrl-C, SIGTERM, a closed terminal) ends every stage with the commands it has started. The script waits
# up to ten seconds for them; it names a process group that survives SIGKILL and exits anyway.
# Exit status: 0 every stage passed; 1 at least one failed; 2 usage error; 129, 130 or 143 interrupted; 141 the reader
# of the output is gone. A caller that ignores SIGPIPE (a GitHub Actions runner does) passes that on and no trap can
# undo it, so a failed write to the output counts as well.
set -euo pipefail

jobs_limit="${CI_JOBS:-2}"
if (($# == 0)) || [[ ! "${jobs_limit}" =~ ^[1-9][0-9]{0,3}$ ]]; then
  echo "usage: CI_JOBS=<positive number> scripts/run-ci-stages.sh <stage target>..." >&2
  exit 2
fi

# The work directory has one set of files for each stage name.
if [[ -n "$(printf '%s\n' "$@" | sort | uniq -d)" ]]; then
  echo "run-ci-stages: a stage is named twice" >&2
  exit 2
fi

work="$(mktemp -d)"

# Succeeds while a process of one of the given process groups runs (a zombie, state Z, does not).
groups_run() {
  ps -A -o pgid=,stat= | awk -v groups="$*" '
    BEGIN { n = split(groups, list, " "); for (i = 1; i <= n; i++) wanted[list[i]] = 1 }
    ($1 in wanted) && $2 !~ /^Z/ { found = 1 }
    END { exit !found }
  '
}

# Waits up to five seconds until no process of the given process groups runs.
groups_end() {
  for _ in {1..50}; do
    groups_run "$@" || return 0
    sleep 0.1
  done
  return 1
}

# Ends the stages that still run and the output that is being printed. `jobs -p` prints the process group of a job from
# the moment it is started; the .group files keep the group of a stage whose shell was killed and is no job any more.
cleanup() {
  local group stages=()
  trap '' HUP INT PIPE TERM
  while IFS= read -r group; do stages+=("${group}"); done < <(
    jobs -p
    cat -- "${work}"/*.group 2> /dev/null || true
  )
  if ((${#stages[@]} > 0)); then
    for group in "${stages[@]}"; do kill -- "-${group}" 2> /dev/null || true; done
    if ! groups_end "${stages[@]}"; then
      for group in "${stages[@]}"; do kill -s KILL -- "-${group}" 2> /dev/null || true; done
      groups_end "${stages[@]}" || echo "run-ci-stages: process groups still run after SIGKILL: ${stages[*]}" >&2
    fi
  fi
  rm -rf -- "${work}"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 141' PIPE
trap 'exit 143' TERM

# Runs one stage and leaves its output and, as the last step, its exit status in the work directory.
run_stage() {
  local stage="$1" status=0
  "${MAKE_COMMAND:-make}" --no-print-directory "${stage}" > "${work}/${stage}.log" 2>&1 < /dev/null || status=$?
  echo "${status}" > "${work}/${stage}.status.part"
  mv -- "${work}/${stage}.status.part" "${work}/${stage}.status"
}

# Starts a stage in a process group of its own, which cleanup ends as a whole.
start_stage() {
  echo "Started $1" || exit 141
  set -m
  (
    trap - EXIT HUP INT PIPE TERM
    run_stage "$1"
  ) &
  set +m
  echo "$!" > "${work}/$1.group"
}

# Prints a file from the background: a signal ends `wait` at once, but not a command in the foreground whose reader is
# stalled. The background job has a process group of its own, so it ignores SIGTTOU (`stty tostop`).
print_file() {
  set -m
  (
    trap - EXIT HUP INT PIPE TERM
    trap '' TTOU
    exec cat -- "$1"
  ) &
  set +m
  wait "$!" || exit 141
}

# Only this loop prints, so the output of two stages never mixes and no stage waits for another.
waiting=("$@")
running=()
failed=()
while ((${#waiting[@]} + ${#running[@]} > 0)); do
  while ((${#waiting[@]} > 0 && ${#running[@]} < jobs_limit)); do
    start_stage "${waiting[0]}"
    running+=("${waiting[0]}")
    waiting=(${waiting[@]+"${waiting[@]:1}"})
  done
  # Read before the status files: a stage that is no job any more and left no status was killed from outside.
  alive="$(jobs -rp)"
  still=()
  for stage in "${running[@]}"; do
    if [[ -f "${work}/${stage}.status" ]]; then
      status="$(< "${work}/${stage}.status")"
      rm -f -- "${work}/${stage}.group"
    elif [[ -z "${alive}" ]]; then
      status=killed
    else
      still+=("${stage}")
      continue
    fi
    echo "=== ${stage} ===" || exit 141
    print_file "${work}/${stage}.log"
    [[ "${status}" == 0 ]] || failed+=("${stage}")
  done
  running=(${still[@]+"${still[@]}"})
  ((${#running[@]} == 0)) || sleep 0.2
done

if ((${#failed[@]} > 0)); then
  echo "Failed stages: ${failed[*]}" >&2
  exit 1
fi
