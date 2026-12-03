# PRD — Security #478: CI App token minted in the same job that runs pull-request code

## Problem

Pull_request workflows mixed a write-capable credential with attacker-controlled code
(Poisoned Pipeline Execution, CWE-94 / CWE-522):

- `graphql-diff.yml` minted the GitHub App token (repository-scoped, created without `owner` or
  `repositories`), then ran `composer install`, `make start` and `make generate-graphql-spec`
  from the PR, and pushed with that token.
- `code-lint-and-prettify.yml` minted the App token, imported the GPG signing key, wrote
  `GPG_PASSPHRASE` into `$GITHUB_ENV` and then ran super-linter, which loads linter configuration
  (executable JavaScript) from the PR, with the App token as `GITHUB_TOKEN`.
- `openapi-diff.yml` ran `bin/console` from the PR with `contents: write` and pushed with
  `github.token`.

Splitting the job is not enough: the workflow file of a `pull_request` run comes from the PR, so
a same-repository PR can edit a privileged job to print the App token or the GPG key. A privileged
job inside a `pull_request` workflow can never be safe. A copied artifact is also attacker
influenced: a PR can commit the destination path as a symlink to `.git/config`, so a plain `cp`
would write outside the intended file.

## Functional Requirements

- **FR-1**: `pull_request` workflows that run PR code (`graphql-diff.yml`,
  `code-lint-and-prettify.yml`, `openapi-diff.yml`) MUST be read-only: no secret, no App token,
  no `contents: write`, `persist-credentials: false`, and they hand data on only as artifacts.
- **FR-2**: Commits are made by separate `workflow_run` workflows (`graphql-spec-commit.yml`,
  `lint-fixes-commit.yml`, `openapi-spec-commit.yml`, all pushing with the repository-scoped App token so CI re-runs) that
  run the default branch's definition,
  only for successful same-repository non-Dependabot pull request runs, never run PR code, and
  check out the PR branch with `persist-credentials: false`.
- **FR-3**: Every artifact MUST be validated before it is installed: a regular non-symlink file,
  no symlink in any component of the fixed destination, the destination not a directory, and
  `realpath -m` of the destination equal to the fixed path in the workspace.
- **FR-4**: The lint patch MUST be validated by the default branch's copy of
  `scripts/validate-lint-patch.sh` before it is applied. Only modifications of existing regular
  files are accepted; modes, symlinks, renames, copies, new and deleted files, `.git`,
  `.github/workflows/`, absolute paths, `..` and symlinked targets or parents are rejected. The
  GPG passphrase MUST NOT be written to `$GITHUB_ENV`.
- **FR-5**: Each `workflow_run` commit workflow MUST verify that the checked-out `HEAD` equals
  `workflow_run.head_sha` and skip otherwise, and MUST push with `--force-with-lease` on the tested SHA so the push succeeds only while the
  remote branch still equals it. Commits stage only the validated data (one spec file, or the
  validated patch applied with `git apply --index`).
- **FR-6**: A static checker (`scripts/check-workflow-secret-isolation.php`, run by
  `make check-workflow-secret-isolation` and `make ci`) MUST enforce, for `pull_request` and
  `pull_request_target` workflows: a declared top-level `permissions:` block, no access to `secrets` other than literal
  `secrets.NAME` (no `toJSON(secrets)`, dynamic index or `secrets: inherit`), no `contents: write` or `write-all`, no privileged secret or
  token action, every checkout with `persist-credentials: false`. For `workflow_run` workflows:
  no untrusted code (the `trusted/` default-branch checkout is the only executable path, and it
  may only be checked out from the default branch of this repository; custom shells and absolute
  interpreter paths count as untrusted code) and every
  checkout with `persist-credentials: false`. For every workflow: no secret written to
  `$GITHUB_ENV`, directly or through an env alias resolved across scopes. It MUST fail when the workflows directory is
  missing or empty.

## Non-Functional Requirements

- **NFR-Security**: Privileged credentials are never used in a job that executes PR-controlled
  code. A privileged `workflow_run` job checks out PR files as data but never executes them. The
  primary guarantee is that `workflow_run` files come from the default branch and are reviewed
  (CODEOWNERS, approved-config-change); the checker is a defence-in-depth denylist, not a proof.
  The upload-only `CODECOV_TOKEN` is an accepted residual risk and is not treated as privileged.
- **NFR-Compatibility**: The required check names (`Openapi-diff`, `GraphQL Inspector`, `lint`,
  `openapi-diff`) are kept. Commits pushed with the App token still re-trigger CI. Pinned action
  SHAs and the Dependabot skip are kept. `workflow_run` workflows only take effect from the
  default branch, so they run for the first time after merge.
- **NFR-Maintainability**: The checker is a set of small final PHP classes using `symfony/yaml`
  from `vendor/`, with methods of at most 20 lines.

## In Scope

- `graphql-diff.yml`, `code-lint-and-prettify.yml` and `openapi-diff.yml` and their new
  `workflow_run` companions.

## Out of Scope

- Workflows that are not triggered by `pull_request`, `pull_request_target` or `workflow_run`.
- Rotating the App key or GPG key.
