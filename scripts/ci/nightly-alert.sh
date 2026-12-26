#!/usr/bin/env bash
# Keep one open issue per failing scheduled run (nightly-alert.yml).
#
# Usage: nightly-alert.sh
# Reads RUN_NAME, RUN_CONCLUSION and RUN_URL of the finished run, and calls `gh issue` with GH_TOKEN and GH_REPO.
# A run that did not succeed opens the issue "Scheduled run failed: <name>", or comments on the open one; the next
# success closes it. Only an issue that the workflow's own bot opened is used.
# Exit status: 0; not 0 when a variable is missing or a call fails.
set -euo pipefail

title="Scheduled run failed: ${RUN_NAME:?}"
number=$(TITLE="$title" gh api "repos/${GH_REPO:?}/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100" \
  --jq '[.[] | select(.title == env.TITLE and .pull_request == null) | .number] | first // empty')

if [ "${RUN_CONCLUSION:?}" = success ]; then
  if [ -n "$number" ]; then
    gh issue close "$number" --comment "Green again: ${RUN_URL:?}"
  fi
elif [ -n "$number" ]; then
  gh issue comment "$number" --body "The run ended as ${RUN_CONCLUSION}: ${RUN_URL:?}"
else
  gh issue create --title "$title" --body "The run ended as ${RUN_CONCLUSION}: ${RUN_URL:?}"
fi
