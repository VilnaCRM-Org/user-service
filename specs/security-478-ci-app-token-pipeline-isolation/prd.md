# PRD — Security #478: CI App token minted in the same job that runs pull-request code

## Problem

Two `pull_request` workflows mixed a write-capable credential with attacker-controlled code
in a single job (Poisoned Pipeline Execution, CWE-94 / CWE-522):

- `graphql-diff.yml` minted the org-wide GitHub App token, then ran `composer install`,
  `make start` (the PR's Makefile and Dockerfiles) and `make generate-graphql-spec`, and then
  pushed with that token.
- `code-lint-and-prettify.yml` minted the App token, imported the org GPG signing key, wrote
  `GPG_PASSPHRASE` into `$GITHUB_ENV` (visible to every later step) and then ran super-linter,
  which loads linter configuration (executable JavaScript) from the PR, with the App token as
  `GITHUB_TOKEN`.

`persist-credentials: false` and the `GIT_ASKPASS` helper already keep the token out of
`.git/config`, but they do not fix the root cause: PR code running on the runner host can plant
`.git/hooks/*`, change `.git/config` or overwrite cached action code, and that code then runs
with the token in a later step.

## Functional Requirements

- **FR-1**: In `graphql-diff.yml` and `code-lint-and-prettify.yml`, the job that runs PR code
  MUST NOT reference `secrets.*` or mint an App token, MUST check out with
  `persist-credentials: false`, and MUST only hand data to the next job as an artifact.
- **FR-2**: The job that mints the App token (and imports the GPG key) MUST run only for
  same-repository, non-Dependabot pull requests, MUST NOT run PR-controlled code (no make,
  composer, npm, docker, php, super-linter or repo scripts), and MUST download the artifact into
  `$RUNNER_TEMP`.
- **FR-3**: The GraphQL privileged job MUST install only the single spec file and commit it.
- **FR-4**: The lint privileged job MUST reject a patch that touches `.github/workflows/`,
  `.git`, symlinks, renames or file modes, before applying it, and MUST NOT write the GPG
  passphrase to `$GITHUB_ENV`.
- **FR-5**: Both workflows declare top-level `permissions: contents: read` and each job
  declares its own minimal `permissions`.
- **FR-6**: A static checker (`scripts/check-workflow-secret-isolation.php`, run by
  `make check-workflow-secret-isolation` and `make ci`) MUST fail when a privileged job in a
  `pull_request` workflow runs untrusted code or writes a secret to `$GITHUB_ENV`, or when any
  `actions/checkout` in such a workflow lacks `persist-credentials: false`.

## Non-Functional Requirements

- **NFR-Security**: A privileged credential and PR-controlled code never share a job. The
  upload-only `CODECOV_TOKEN` is not treated as privileged.
- **NFR-Compatibility**: Commits pushed with the App token still re-trigger CI as before. The
  GraphQL Inspector step keeps working with `github.token` and `checks: write`. Existing pinned
  action SHAs and the Dependabot skip are kept.
- **NFR-Maintainability**: The checker is a small PHP script using `symfony/yaml` from
  `vendor/`, with functions of at most 20 lines.

## Out of Scope

- `openapi-diff.yml`, which uses only the repository-scoped `github.token`.
- Workflows that are not triggered by `pull_request` or `pull_request_target`.
- Rotating the App key or GPG key.
