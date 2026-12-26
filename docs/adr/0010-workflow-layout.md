# 0010. Workflow layout

Planning decisions: DD-08 (workflow layout), DD-13 (behaviour when secrets are absent).

## Context

Required status checks must stay meaningful for pull requests that change only documentation, and a repository that has not configured optional secrets must still be green. The PHP workflows grouped gates inconsistently and failed when the release secrets were missing.

## Decision

The workflow files group gates by what they share: cache, services and trigger types. Since 2026-12-26 short gates with the same tools share one job, with one step per gate that runs also when an earlier one failed: most jobs ran for less than a minute and spent more time on their start than on their check. A pull request that is ready has at most 25 jobs. Security checks run on every pull request, also on a draft; the end-to-end, Schemathesis and smoke load jobs fail at once on a draft and run when it is ready. A push to `main` repeats the checks, because the image publication reads their results (`release-ci-check.py`). Steps are written inline, with no composite action and no reusable workflow. The workflows with long jobs start with a job that detects whether anything other than documentation changed; the jobs that depend on it are skipped for a documentation-only change. A skipped job counts as a passing check, where a path filter on the workflow would leave a required check pending. Jobs that depend on labels or on the title live in `change-control.yml`, the only workflow that also reacts to edited and labelled events.

No step reads a secret in a condition. The first step of a job that needs an optional secret maps it to a variable, writes a notice to the log and sets an output; later steps depend on that output. This covers the coverage token, the release App and the personal access token of the sync. Code-scanning uploads are skipped on forks and by default in private repositories, and a repository variable switches them.

## Consequences

Matrix jobs have an aggregator job with a fixed name that is the required check. `docs/repository-settings.md` lists the required check names, and the invariants gate fails when a job name is missing from it. A job in which everything was skipped is green and says why.

Alternatives rejected: one workflow per gate, one job per gate (until 2026-12-26), an empty job that keeps the name of a removed check, a third-party path filter action, `continue-on-error` for optional steps, and path filters on the workflow itself.
