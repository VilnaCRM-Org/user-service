#!/usr/bin/env bash
# Run stages of `make ci` side by side (docs/adr/0009-make-execution-model.md, amendment).
#
# Usage: CI_JOBS=<n> MAKE_COMMAND=<make> scripts/run-ci-stages.sh <stage target>...
#
# At most CI_JOBS stages (default 3) run at a time. Each is a make of its own, started without -j, so the gates of a
# stage stay in order and cargo does not take its number of jobs from a jobserver of make. The output of a stage is
# printed as one block when it finishes. A failed stage does not stop the others; the last line names every failed one.
# An interrupt (Ctrl-C, SIGTERM, a closed terminal) ends every stage with the commands it has started.
# Exit status: 0 every stage passed; 1 at least one failed; 2 usage error; 129, 130 or 143 interrupted.
set -euo pipefail

jobs_limit="${CI_JOBS:-3}"
if (($# == 0)) || [[ ! "${jobs_limit}" =~ ^[1-9][0-9]{0,3}$ ]]; then
  echo "usage: CI_JOBS=<positive number> scripts/run-ci-stages.sh <stage target>..." >&2
  exit 2
fi

work="$(mktemp -d)"
pids=()

cleanup() {
  local pid
  for pid in ${pids[@]+"${pids[@]}"}; do
    kill "${pid}" 2> /dev/null || true
  done
  wait 2> /dev/null || true
  rm -rf -- "${work}"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

run_stage() {
  local stage="$1" child status=0
  # The stage gets a process group of its own (set -m), so that an interrupt ends every command it has started: a
  # command that a script starts in the background ignores SIGINT.
  set -m
  "${MAKE_COMMAND:-make}" --no-print-directory "${stage}" > "${work}/${stage}.log" 2>&1 < /dev/null &
  child=$!
  set +m
  trap 'kill -- "-${child}" 2> /dev/null || true; exit 143' HUP INT TERM
  wait "${child}" || status=$?
  # One block at a time: mkdir is the lock.
  until mkdir "${work}/print.lock" 2> /dev/null; do sleep 0.1; done
  echo "=== ${stage} ==="
  cat -- "${work}/${stage}.log"
  rmdir "${work}/print.lock"
  return "${status}"
}

for stage in "$@"; do
  while (($(jobs -rp | wc -l) >= jobs_limit)); do sleep 0.2; done
  echo "Started ${stage}"
  run_stage "${stage}" &
  pids+=("$!")
done

failed=()
index=0
for stage in "$@"; do
  wait "${pids[index]}" || failed+=("${stage}")
  index=$((index + 1))
done
pids=()

if ((${#failed[@]} > 0)); then
  echo "Failed stages: ${failed[*]}" >&2
  exit 1
fi
