# Stories — Security #478

## Story 1 — Split graphql-diff.yml into untrusted and privileged jobs (FR-1, FR-2, FR-3, FR-5)

**Change**

- `generate-spec` (no secrets): setup-php, checkout with `persist-credentials: false`,
  `composer install`, `make start`, `make generate-graphql-spec`, `docker cp`, then uploads
  `.github/graphql-spec/spec` as the `graphql-spec` artifact.
- `commit-spec` (`needs: generate-spec`, same-repo non-Dependabot only): mints the App token,
  checks out with `persist-credentials: false`, downloads the artifact into `$RUNNER_TEMP`,
  copies the single spec file in place and commits it with `EndBug/add-and-commit`.
- `graphql-inspector` (`needs: generate-spec`, `checks: write`, `github.token` only): downloads
  the artifact and runs GraphQL Inspector.

**Test mapping**

- Positive: the checker passes on the repository workflows; a correctly split fixture passes.
- Negative: a fixture with an App-token job running `make start` fails; an App-token job whose
  checkout lacks `persist-credentials: false` fails.
- Not covered by an automated test: the runtime behaviour of the workflow on GitHub (pushing the
  spec commit, the inspector check). It needs a real pull request to confirm.

**Verify**

```bash
make check-workflow-secret-isolation
```

## Story 2 — Split code-lint-and-prettify.yml and validate the patch (FR-1, FR-2, FR-4, FR-5)

**Change**

- `lint` (no secrets): checkout with `persist-credentials: false`, super-linter in fix mode
  with `github.token`, then uploads `git diff --binary` as the `lint-fixes-patch` artifact.
- `commit-fixes` (`needs: lint`, same-repo non-Dependabot only): mints the App token, checks
  out, downloads the patch into `$RUNNER_TEMP`, rejects forbidden paths, symlinks, renames and
  mode changes, applies it, imports the GPG key and commits with `git-auto-commit-action`.
  `GPG_PASSPHRASE` is passed only through the `env` of the steps that need it.

**Test mapping**

- Positive: the checker passes on the repository workflows.
- Negative: a fixture that echoes a secret to `$GITHUB_ENV` fails.
- Not covered by an automated test: the patch validation shell script inside the workflow. It
  needs a real pull request, or a hand-built patch, to confirm.

**Verify**

```bash
make check-workflow-secret-isolation
```

## Story 3 — Regression checker wired into CI (FR-6)

**Change**

- `scripts/check-workflow-secret-isolation.php` (entry point), `scripts/WorkflowSecretIsolationChecker.php` and `scripts/WorkflowJobInspector.php` (with the `PRIVILEGED_SECRETS` constant).
- Makefile target `check-workflow-secret-isolation` (optional `WORKFLOWS_DIR`), added to
  `ci-static-analysis` and `ci-sequential`.
- `tests/CLI/bats/make_workflow_secret_isolation_tests.bats` and the "CI credential isolation"
  section of `docs/security.md`.

**Test mapping**

- The bats file covers the repository, a privileged job running `make`, a checkout without
  `persist-credentials: false`, a secret written to `$GITHUB_ENV`, and a correct split.

**Verify**

```bash
make check-workflow-secret-isolation
bats tests/CLI/bats/make_workflow_secret_isolation_tests.bats
```
