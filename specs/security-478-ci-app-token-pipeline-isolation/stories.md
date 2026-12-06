# Stories — Security #478

## Story 1 — Read-only GraphQL workflow and a privileged commit workflow (FR-1, FR-2, FR-3, FR-5)

**Change**

- `graphql-diff.yml` (`pull_request`, `contents: read`): job `graphql-diff` (name `Openapi-diff`)
  generates the spec and uploads the `graphql-spec` artifact. Job `graphql-inspector`
  (`GraphQL Inspector`, `contents: read`, `checks: write`) downloads it and installs it with the
  artifact guard before running GraphQL Inspector.
- `graphql-spec-commit.yml` (`workflow_run`): mints the App token, checks out the PR branch with
  `persist-credentials: false`, verifies `HEAD == head_sha`, downloads the artifact by run id,
  applies the artifact guard, copies the file, stages only that file and commits. The push uses
  `--force-with-lease=refs/heads/$BRANCH:$TESTED_SHA`, pinned to the tested `head_sha`, so it is
  refused when the branch moved after the `HEAD == head_sha` check (the same lease is used by
  `lint-fixes-commit.yml` and `openapi-spec-commit.yml`).

**Artifact guard**

The artifact must be a regular, non-symlink file. No component of the destination
(`.github`, `.github/graphql-spec`, `.github/graphql-spec/spec`) may be a symlink, the
destination must not be a directory, and `realpath -m` of the destination must equal the fixed
path inside the workspace.

**Test mapping**

- Positive: the checker passes on the repository workflows.
- Negative: the bats fixtures for the read-only and workflow_run rules (see Story 3).
- Not covered by an automated test: the runtime behaviour on GitHub (artifact hand-off, the
  commit, the guard step) and the first run after merge.

## Story 2 — Read-only lint workflow and a privileged fix commit workflow (FR-1, FR-2, FR-4, FR-5)

**Change**

- `code-lint-and-prettify.yml`: only the read-only `lint` job, which uploads the patch.
- `lint-fixes-commit.yml` (`workflow_run`): mints the App token, checks out the PR branch and the
  default branch into `trusted/`, verifies `HEAD == head_sha`, runs
  `bash trusted/scripts/validate-lint-patch.sh`, applies the patch, imports the GPG key and
  commits. `GPG_PASSPHRASE` only goes through `with.passphrase` and step `env`.
- `scripts/validate-lint-patch.sh` accepts only modifications of existing regular files.

**Test mapping**

- `tests/CLI/bats/make_validate_lint_patch_tests.bats` builds a temporary git repository under
  `var/` and real patches: empty, valid modification, workflow path, mode change, symlink,
  rename, new file and a symlinked parent directory.

## Story 3 — openapi-diff and the regression checker (FR-1, FR-2, FR-3, FR-6)

**Change**

- `openapi-diff.yml` is read-only, uploads the `openapi-spec` artifact and diffs the generated
  spec against the `base` checkout. `openapi-spec-commit.yml` (`workflow_run`, App token) applies the same artifact guard and stale check and commits.
- `scripts/check-workflow-secret-isolation.php`, `WorkflowSecretIsolationChecker`,
  `WorkflowJobInspector` (`PRIVILEGED_SECRETS`, `TRUSTED_DIRECTORY`), `WorkflowPermissionInspector`
  and `WorkflowEnvLeakInspector`; the Makefile target `check-workflow-secret-isolation`; the
  "CI credential isolation" section of `docs/security.md`.

**Rule notes**

- A workflow file that parses to no mapping is reported as `check failed: workflow does not contain a mapping`
  (non-zero exit) and the other files are still checked.
- `$PWD/trusted/...` (and the other workspace-root spellings) is trusted after a verified checkout
  exactly as `trusted/...`, through the shared `WORKSPACE_ROOT`; `..` and missing proof still fail.
- A step that changes directory (`cd`, `pushd`, `popd`, `shopt -s autocd`, also through quoted
  spellings such as `c''d`), uses ANSI-C or locale quoting (`$'...'`, `$"..."`), or sets `PWD`,
  `OLDPWD`, `GITHUB_WORKSPACE`, `HOME` or `CDPATH` (by assignment, `read`, `printf -v`, `for`,
  `export` or any other bare use of the name) in its run block or its `env` gets no
  trusted-path exemption.
- Privileged secret names are matched only inside `${{ }}` bodies, token actions only in `uses`.
- Any secret alias named in run text counts as a possible expansion, including inside single quotes,
  because heredocs, `eval` and `sh -c` re-evaluate quoted text.

**Test mapping**

`tests/CLI/bats/make_workflow_secret_isolation_tests.bats` covers: the repository passes;
a pull_request workflow with a privileged secret, an index-notation secret, a workflow-level
`env` secret, `contents: write`, `write-all`, a `pull_request_target` workflow, a checkout with
`persist-credentials: true` or none (all fail); a read-only job with `checks: write` (passes);
workflow_run jobs using super-linter, setup-node, `make`, `bash ./ci.sh`, `bash scripts/x.sh`,
`vendor/bin/phpunit`, python on a file, a `trusted/../` escape, a local action, a checkout without
`persist-credentials: false` (all fail); a workflow_run job running
`bash trusted/scripts/validate-lint-patch.sh`, `bash ./trusted/...` and a default-branch trusted checkout (pass); a trusted checkout of `head_sha` or another repository, a PR-head root checkout providing `trusted/ci.sh`, a `trusted/` path or `./trusted` action with no trusted checkout, a trusted checkout after a root checkout without a reservation step, a later checkout or artifact download into `trusted/`, a skipped reservation or trusted checkout, a reservation under another condition or with continue-on-error, a trusted step under `always()`, a shared condition on `env` changed through `$GITHUB_ENV` or on the output of a later step, a shared condition calling `hashFiles()` or `!success()`, conditions that differ only in white space inside a string literal, a second trusted checkout after a write into `trusted/`, a reservation that is only a shell comment, a run step that copies a file into `trusted/`, a checkout into `trusted/sub` as the only checkout, `rm -rf trusted*` or `cp evil.sh {x,./trusted}/scripts/x.sh` after the trusted checkout, a disjoint checkout after a root checkout, a second checkout below an earlier disjoint one, a disjoint checkout after a run step or a reservation step that may create a symlink (fail); reservation, checkout and trusted step under one condition (pass); a reserved trusted checkout after a root checkout and a trusted checkout as the only checkout (pass); a trusted-script step under another step or job `working-directory` (fail); reservation and trusted step resetting a workflow default to `.` or `./`, a checkout into a disjoint path before any untrusted checkout, a guard message containing `#`, `touch trusted-status.txt trusted+status.txt 'trusted!status.txt' trusted,status.txt 'trusted,status}.txt' {trusted} trusted.log trusted#1`, an echoed `../` and an uncommented guard (pass); a custom shell (step, job and workflow level), `/bin/bash ci.sh` and `/usr/bin/env python x` (fail); a step that copies or redirects a file into `trusted/` and runs it in the same step (fails) while a plain `bash trusted/scripts/x.sh` (passes); a quoted interpreter after `then`/`do` keywords or after a launcher with a numeric option value or an option value (`timeout 10 "bash" ci.sh`, `sudo -u root "bash" ci.sh`, `timeout -s KILL 10 "bash" ci.sh`, fail) and a quoted word that is only an argument (`nice -n 5 grep 'bash' README.md`, `timeout 10s grep "sh" README.md`, pass); `format('}}{0}', toJSON(secrets))` (fails) and the same with a `'secrets'` literal (passes); a bare `toJSON(secrets)` alias written to `$GITHUB_ENV` (fails) and a `toJSON('secrets')` literal (passes); `toJSON(secrets)`, `secrets[matrix.name]`, `secrets: inherit` (fail) and explicit non-privileged secrets (pass); an alias forwarded through two env scopes (fails), an inner override (passes) a literal `$A` in an env value and a literal `secrets.example` env value (pass); `github.ref_name == 'secrets'` in a condition and `echo "make a backup"` (pass); a secret written to `$GITHUB_ENV`
directly, by index notation and through an env alias (fail); `toJSON(github)`, `toJSON(steps)`,
`toJSON(needs)` and `toJSON(env)` with a secret alias written to `$GITHUB_ENV` (fail) while `github.ref`
and `toJSON(env)` without a secret alias (pass); a quoted interpreter in a case arm
(`y) "bash" ci.sh;;`, fails) and a quoted argument there (passes); `cp evil.sh "$PWD/trusted/ci.sh"` or
`"${{ github.workspace }}/trusted/ci.sh"` followed by `bash trusted/ci.sh` in one step or a later step
(fail); `bash -eu trusted/scripts/x.sh` (passes) with a write into `trusted/` in the same step (fails); `node -r trusted/x.js evil.js` and `node --require trusted/x.js evil.js` after a trusted checkout (fail);
a launcher followed by 40 repeated options and a quoted argument (passes) with a command on the next
line (fails, so the pathological line cannot hide it); a nonexistent or empty workflows
directory (fails closed); a comments-only file next to a failing file (both reported); `bash "$PWD/trusted/ci.sh"` after a verified checkout (passes), without one or with `..` (fails); a step `name` that mentions a privileged secret (passes) against a real `${{ secrets.X }}` or token `uses` (fails); `echo 'X=$ALIAS'`, an unquoted heredoc and `bash -c '...$ALIAS...'`, `"$ALIAS"`, `'a'"$ALIAS"` and `"it's $ALIAS"` (all fail).

**Verify**

```bash
make check-workflow-secret-isolation
bats tests/CLI/bats/make_workflow_secret_isolation_tests.bats
bats tests/CLI/bats/make_validate_lint_patch_tests.bats
```
