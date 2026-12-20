#!/usr/bin/env bash
# Classify the change of a pull request for the Bats jobs of tests.yml.
#
# Usage: detect-tooling-changes.sh >> "$GITHUB_OUTPUT"
# Reads BASE_SHA and HEAD_SHA (the base and the head commit of the pull request). The Bats suite tests the Makefile, the
# scripts, the configuration and the workflows; a change that touches only Rust sources of the service crates
# (`crates/**/*.rs`, not their Cargo.toml) and documentation (`*.md`, `docs/**`, `LICENSE`, `.github/ISSUE_TEMPLATE/**`,
# `.github/pull_request_template.md`, `.claude/skills/**`, `specs/**`, as in detect-changes.sh) cannot change its result
# and prints `tooling=false`. Everything else prints `tooling=true`, and so does a push or a schedule (no pull-request
# commits are given) and a change that cannot be read or is empty: a gate that is skipped by mistake is worse than one
# that runs.
# Exit status: 0 always; the only output on standard output is the `tooling=` line.
set -euo pipefail

tooling=true

if [ -n "${BASE_SHA-}" ] && [ -n "${HEAD_SHA-}" ]; then
  if changed=$(git -c core.quotepath=off diff --name-only --no-renames "${BASE_SHA}...${HEAD_SHA}" 2>/dev/null); then
    unrelated_only=true
    seen=false
    while IFS= read -r path; do
      [ -n "$path" ] || continue
      seen=true
      case "$path" in
        crates/*.rs) ;;
        *.md | docs/* | LICENSE | .github/ISSUE_TEMPLATE/* | .claude/skills/* | specs/*) ;;
        *)
          unrelated_only=false
          break
          ;;
      esac
    done <<<"$changed"
    if [ "$seen" = true ] && [ "$unrelated_only" = true ]; then
      tooling=false
    fi
  else
    echo "detect-tooling-changes.sh: could not compare ${BASE_SHA} with ${HEAD_SHA}; treating the change as tooling" >&2
  fi
fi

echo "tooling=${tooling}"
