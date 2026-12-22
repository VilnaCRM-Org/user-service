#!/usr/bin/env bash
# Run stages of `make ci` side by side (docs/adr/0009-make-execution-model.md, amendment).
#
# Usage: CI_JOBS=<n> MAKE_COMMAND=<make> scripts/run-ci-stages.sh <stage target>...
#
# At most CI_JOBS stages (default 2) run at a time. Each is a make of its own, started without -j, so the gates of a
# stage stay in order and cargo does not take its number of jobs from a jobserver of make. The output of a stage is
# printed as one block when it finishes. A failed stage does not stop the others; the last line names every failed one.
# An interrupt (Ctrl-C, SIGTERM, a closed terminal) ends every stage with the commands it has started, and the script
# exits when they are gone.
# Exit status: 0 every stage passed; 1 at least one failed; 2 usage error; 129, 130 or 143 interrupted.
set -euo pipefail

jobs_limit="${CI_JOBS:-2}"
if (($# == 0)) || [[ ! "${jobs_limit}" =~ ^[1-9][0-9]{0,3}$ ]]; then
  echo "usage: CI_JOBS=<positive number> scripts/run-ci-stages.sh <stage target>..." >&2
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

# Ends the stages that still run. `jobs -p` has a stage from the moment it is started, and prints the process group.
cleanup() {
  local group stages=()
  trap '' HUP INT TERM
  while IFS= read -r group; do stages+=("${group}"); done < <(jobs -p)
  if ((${#stages[@]} > 0)); then
    for group in "${stages[@]}"; do kill -- "-${group}" 2> /dev/null || true; done
    if ! groups_end "${stages[@]}"; then
      for group in "${stages[@]}"; do kill -s KILL -- "-${group}" 2> /dev/null || true; done
      groups_end "${stages[@]}" || echo "run-ci-stages: a command of a stopped stage still runs" >&2
    fi
  fi
  rm -rf -- "${work}"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

run_stage() {
  local stage="$1" status=0
  "${MAKE_COMMAND:-make}" --no-print-directory "${stage}" > "${work}/${stage}.log" 2>&1 < /dev/null || status=$?
  # The stage is a background process group: without this, a terminal with `stty tostop` would stop it here.
  trap '' TTOU
  # One block at a time: mkdir is the lock.
  until mkdir "${work}/print.lock" 2> /dev/null; do sleep 0.1; done
  echo "=== ${stage} ==="
  cat -- "${work}/${stage}.log"
  rmdir "${work}/print.lock"
  return "${status}"
}

pids=()
for stage in "$@"; do
  while (($(jobs -rp | wc -l) >= jobs_limit)); do sleep 0.2; done
  echo "Started ${stage}"
  # A process group of its own for every stage, which cleanup ends as a whole.
  set -m
  (
    trap - EXIT HUP INT TERM
    run_stage "${stage}"
  ) &
  set +m
  pids+=("$!")
done

failed=()
index=0
for stage in "$@"; do
  wait "${pids[index]}" || failed+=("${stage}")
  index=$((index + 1))
done

if ((${#failed[@]} > 0)); then
  echo "Failed stages: ${failed[*]}" >&2
  exit 1
fi
