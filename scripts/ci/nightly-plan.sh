#!/usr/bin/env bash
# Decide whether the nightly mutation and Bats suites have to run (scheduled.yml).
#
# Usage: nightly-plan.sh >> "$GITHUB_OUTPUT"
# Reads GITHUB_REPOSITORY, GITHUB_SHA and GITHUB_EVENT_NAME, and calls `gh api` with GH_TOKEN. Prints `needed=false`
# when an earlier run of scheduled.yml on this commit passed both suites, and `needed=true` otherwise: a run started
# by hand always runs them, and so does a night on which the earlier runs cannot be read.
# Exit status: 0 always; the only output on standard output is the `needed=` line.
set -euo pipefail

runs="repos/${GITHUB_REPOSITORY-}/actions/workflows/scheduled.yml/runs?head_sha=${GITHUB_SHA-}&status=success&per_page=30"
# A weekly run skips both suites and is green too, so the jobs decide and not the run.
passed='[.jobs[] | select(.conclusion == "success") | .name] | contains(["Mutation tests", "Makefile tests (Bats)"])'

needed=true
if [ "${GITHUB_EVENT_NAME-}" = schedule ]; then
  if ids=$(gh api "$runs" --jq '.workflow_runs[].id'); then
    for id in $ids; do
      if [ "$(gh api "repos/${GITHUB_REPOSITORY}/actions/runs/${id}/jobs?per_page=100" --jq "$passed")" = true ]; then
        needed=false
        break
      fi
    done
  else
    echo 'nightly-plan.sh: the earlier runs could not be read; running the suites' >&2
  fi
fi

echo "needed=${needed}"
