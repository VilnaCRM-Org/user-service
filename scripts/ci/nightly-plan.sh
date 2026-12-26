#!/usr/bin/env bash
# Find out what the nightly run does not have to test again (scheduled.yml).
#
# Usage: nightly-plan.sh >> "$GITHUB_OUTPUT"
# Reads GITHUB_REPOSITORY, GITHUB_SHA and GITHUB_EVENT_NAME, and calls `gh api` with GH_TOKEN. Prints `bats=false` when
# the Bats suite passed in an earlier run of scheduled.yml on this commit and `bats=true` otherwise, and `passed=` with
# the mutation parts (`<p>/<n>`, separated by blanks) that passed in those runs, green or red as a whole: a run covers
# only some parts, so each part counts for itself (mutation-plan.sh leaves them out). Only runs that the schedule
# started count, since those always use the workflow of the default branch. A run started by hand tests everything
# again, and so does a night on which the earlier runs cannot be read.
# Exit status: 0 always; standard output holds only the two lines.
set -euo pipefail

runs="repos/${GITHUB_REPOSITORY-}/actions/workflows/scheduled.yml/runs?head_sha=${GITHUB_SHA-}&event=schedule&per_page=100"

names=''
if [ "${GITHUB_EVENT_NAME-}" = schedule ]; then
  if ids=$(gh api "$runs" --jq '.workflow_runs[].id'); then
    for id in $ids; do
      names+=$(gh api "repos/${GITHUB_REPOSITORY}/actions/runs/${id}/jobs?per_page=100" \
        --jq '.jobs[] | select(.conclusion == "success") | .name') ||
        echo "nightly-plan.sh: the jobs of run ${id} could not be read; they do not count" >&2
      names+=$'\n'
    done
  else
    echo 'nightly-plan.sh: the earlier runs could not be read; running the suites' >&2
  fi
fi

bats=true
passed=''
while IFS= read -r name; do
  case "$name" in
  'Makefile tests (Bats)') bats=false ;;
  'Mutation shard '*) passed+="${passed:+ }${name#Mutation shard }" ;;
  esac
done <<<"$names"

echo "bats=${bats}"
echo "passed=${passed}"
