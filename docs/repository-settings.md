# Repository settings

A repository created from this template starts with the files, workflows and gates, but a few settings live in the hosting platform and cannot be committed. This document lists what a maintainer applies once, in the settings of the repository or of the organisation. Nothing here is checked by a gate except the job names of the pull-request workflows: `make validate-invariants` fails when a job of a pull-request workflow is missing from the tables below.

A service that adds pull-request workflows of its own lists their jobs in a second document, docs/repository-settings-service.md, in the same table format. The template does not ship that file, so a sync never touches it, while this document is replaced by the template's copy on every sync. `make validate-invariants` accepts a job that is listed in either document.

## Contents

- [Required status checks](#required-status-checks)
- [Merging](#merging)
- [Migrate branch protection](#migrate-branch-protection)
- [Environments](#environments)
- [Release identity](#release-identity)
- [Private vulnerability reporting](#private-vulnerability-reporting)
- [Review App](#review-app)
- [Secrets and variables](#secrets-and-variables)
- [Labels to create](#labels-to-create)
- [Code scanning](#code-scanning)
- [Governance follow-ups](#governance-follow-ups)

## Required status checks

Every pull-request workflow runs on pull requests to `main` and on pushes to `main`. The tables name every job by its id, with the check name that GitHub shows in brackets. Mark the jobs in the column "Required" as required status checks of the branch protection of `main`.

A job that is skipped counts as passing for a required check. This is intended for a documentation-only change: jobs that depend on the change detection (the "code" jobs) are skipped for a documentation-only change. Every job is a "code" job except the `changes` job itself and `secrets-scan`, `lint-repo`, `invariants`, `docs-check`, `title` and `validate-configuration`, which run for every change. The job `title` is also skipped for Dependabot pull requests and for pull requests labelled `template_sync`. A job that has nothing to do reports why in its log.

The `changes` job of each workflow is a required check too, under a name of its own ("Changes (Quality)", "Changes (Tests)" and so on). This is what makes a failure of the change detection block the merge: when `changes` fails or is cancelled, every code job that needs it is skipped, and the skipped jobs would count as passing, so the red `changes` check is the only signal left. The names are unique because a required check is matched by name: seven checks called "Changes" would all be satisfied by any one of them.

The matrix jobs have an aggregator job with a fixed name. The aggregator is the required check, because the names of the matrix jobs depend on the number of shards and groups: mark the aggregator, never a matrix job. The Makefile tests (Bats, G16) have no pull-request job since the owner decision of 2026-12-20; `make bats` runs them on demand.

### `quality.yml` (Quality)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Quality) | none (decides which jobs run) | yes |
| `format-check` | Formatting check | G1 | yes |
| `static-analysis` | Static analysis | G2 | yes |
| `clippy-sarif-upload` | Static-analysis findings upload | none (publication) | no |
| `complexity` | Complexity limits | G3 | yes |
| `architecture` | Architecture boundaries | G4 | yes |
| `manifest` | Manifest and lock validation | G5 | yes |
| `crate-isolation` | Crate isolation | G29 | yes |
| `query-metadata` | Persistence query metadata | G30 | yes |
| `check-requirements` | Configuration check | G6 | yes |
| `dependency-policy` | Dependency policy | G7 | yes |
| `unused-dependencies` | Unused dependencies | G8 | yes |

### `tests.yml` (Tests)

The production image and the Schemathesis fixtures image are built once per run (`build-image`, `build-fixtures-image`) and passed to the jobs that run them (`image-scan`, `schemathesis` and the four `smoke-load-tests-shard` jobs, which `smoke-load-tests` aggregates) as the workflow artifacts `prod-image` and `fixtures-image`, which are loaded with `docker load`. This is why those three jobs live in `tests.yml` and not in `security.yml`, `contracts.yml` and `load-tests.yml`.

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Tests) | none | yes |
| `tests` | Tests and coverage | G11, G12, G14 | yes |
| `e2e-tests` | End-to-end tests | G13 | yes |
| `build-image` | Production image build | none (builds the production image once for the jobs below) | yes |
| `build-fixtures-image` | Fixtures image build | none (builds the Schemathesis seed image once) | yes |
| `image-scan` | Production-image scan | G10 | yes |
| `schemathesis` | Schemathesis | G21 | yes |
| `smoke-load-tests-shard` | Smoke load tests (shard 1/4) to (shard 4/4) | G22 | no (its result is required through the next row) |
| `smoke-load-tests` | Smoke load tests | G22 | yes (passes when the four shards pass) |

### `contracts.yml` (Contracts)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Contracts) | none | yes |
| `contract-snapshots` | Contract snapshots | G17 | yes |
| `openapi-lint` | OpenAPI lint | G18 | yes |

### `change-control.yml` (Change control)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Change control) | none | yes |
| `title` | Pull-request title | G28 | yes |
| `validate-configuration` | Protected configuration | G25 | yes |
| `openapi-diff` | OpenAPI breaking changes | G19 | yes |
| `graphql-diff` | GraphQL breaking changes | G20 | yes |

### `load-tests.yml` (Load tests)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Load tests) | none | yes |
| `lint-load-tests` | Load-script lint | G24 | yes |

### `security.yml` (Security)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Security) | none | yes |
| `secrets-scan` | Secrets scan | G9 | yes |
| `codeql` | CodeQL | none (publication) | no |

### `repository.yml` (Repository)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Repository) | none | yes |
| `lint-repo` | Repository lint | G23 | yes |
| `invariants` | Repository invariants | G31 | yes |
| `docs-check` | Documentation drift | G26 | yes |
| `architecture-model` | Architecture model | G27 | yes |

### `service.yml` (Service)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Service) | none | yes |
| `service-checks` | Service checks | `make service-checks`: pooler safety, migration lint, the stack greps, no-legacy, secret isolation, flags lint, gate lanes, chart tests, promtool, route drift | yes |

### `supply-chain.yml` (Supply chain)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `dependency-review` | Dependency review | blocks a pull request that adds a vulnerable dependency | yes |
| `cargo-audit` | Advisory audit | `cargo audit --deny warnings` | yes |

The jobs that are not required have a reason:

- `clippy-sarif-upload` and `codeql` publish findings to code scanning. They are not gates, and they are skipped where code scanning is not available (see [Code scanning](#code-scanning)).

The jobs of `supply-chain.yml` named `dependency-policy` and `secrets-scan` run only on the daily schedule, and `dependency-review` only on pull requests. `cargo-audit` runs on all three.

The workflows `release.yml`, `release-image.yml`, `template-sync-app.yml`, `template-sync-pat.yml`, `coverage.yml` and `scheduled.yml` do not run on pull requests, so they have no status check. A failed scheduled run is a failed workflow run with GitHub's standard notification; an issue is opened automatically only for findings of the weekly image scan (job `image-findings-issue` of `scheduled.yml`, which links to the run and names no finding).

## Merging

- Allow squash merging and disable merge commits and rebase merging.
- Set the default commit message of a squash merge to "Pull request title and description". The check of the pull-request title (gate G28) validates the title in the form `type(#issue): subject`, and the release reads the squashed commit on `main`. The settings that start with "Pull request title" use the checked title as the subject; "Default message" does not, and then the release version is derived from text that nobody checked. With "Pull request title and description" a `BREAKING CHANGE:` footer written as the last paragraph of the pull-request description becomes the body of the squash commit, which the release reads.
- Require branches to be up to date before merging, so that the required checks ran on the merged result.
- Delete head branches after merge.

## Migrate branch protection

The branch protection of `main` still requires the checks of the PHP service: `PHPUnit`, `Psalm`, `Deptrac`, `Behat`, `Infection`, `Spectral Lint`, `GraphQL Inspector`, `symfony-checks` and `Workflow lint`. No workflow of this repository reports them any more, so a protection that keeps them leaves every pull request "Expected" and blocked for good. A maintainer with admin rights applies the steps below before the rewrite is merged. They need the `gh` CLI, signed in with a token that has the `repo` scope (administration of the repository).

1. Read the checks that `main` requires now and keep the output, so that the change can be undone:

   ```bash
   gh api repos/VilnaCRM-Org/user-service/branches/main/protection/required_status_checks > required-checks-before.json
   ```

2. Add the new names next to the old ones, so that the protection never has fewer checks than before. Send the old contexts too (copy them from `required-checks-before.json`); the request replaces the whole list. The new list has the 40 names of the column "Check name" whose "Required" cell says `yes` in the tables above (the matrix jobs are not listed, the aggregator `Smoke load tests` is):

   1. Changes (Quality)
   2. Formatting check
   3. Static analysis
   4. Complexity limits
   5. Architecture boundaries
   6. Manifest and lock validation
   7. Crate isolation
   8. Persistence query metadata
   9. Configuration check
   10. Dependency policy
   11. Unused dependencies
   12. Changes (Tests)
   13. Tests and coverage
   14. End-to-end tests
   15. Production image build
   16. Fixtures image build
   17. Production-image scan
   18. Schemathesis
   19. Smoke load tests
   20. Changes (Contracts)
   21. Contract snapshots
   22. OpenAPI lint
   23. Changes (Change control)
   24. Pull-request title
   25. Protected configuration
   26. OpenAPI breaking changes
   27. GraphQL breaking changes
   28. Changes (Load tests)
   29. Load-script lint
   30. Changes (Security)
   31. Secrets scan
   32. Changes (Repository)
   33. Repository lint
   34. Repository invariants
   35. Documentation drift
   36. Architecture model
   37. Changes (Service)
   38. Service checks
   39. Dependency review
   40. Advisory audit

   ```bash
   gh api -X PATCH repos/VilnaCRM-Org/user-service/branches/main/protection/required_status_checks \
     --input - <<'JSON'
   {
     "strict": true,
     "checks": [
       {"context": "Changes (Quality)"},
      {"context": "Formatting check"},
      {"context": "Static analysis"},
      {"context": "Complexity limits"},
      {"context": "Architecture boundaries"},
      {"context": "Manifest and lock validation"},
      {"context": "Crate isolation"},
      {"context": "Persistence query metadata"},
      {"context": "Configuration check"},
      {"context": "Dependency policy"},
      {"context": "Unused dependencies"},
      {"context": "Changes (Tests)"},
      {"context": "Tests and coverage"},
      {"context": "End-to-end tests"},
      {"context": "Production image build"},
      {"context": "Fixtures image build"},
      {"context": "Production-image scan"},
      {"context": "Schemathesis"},
      {"context": "Smoke load tests"},
      {"context": "Changes (Contracts)"},
      {"context": "Contract snapshots"},
      {"context": "OpenAPI lint"},
      {"context": "Changes (Change control)"},
      {"context": "Pull-request title"},
      {"context": "Protected configuration"},
      {"context": "OpenAPI breaking changes"},
      {"context": "GraphQL breaking changes"},
      {"context": "Changes (Load tests)"},
      {"context": "Load-script lint"},
      {"context": "Changes (Security)"},
      {"context": "Secrets scan"},
      {"context": "Changes (Repository)"},
      {"context": "Repository lint"},
      {"context": "Repository invariants"},
      {"context": "Documentation drift"},
      {"context": "Architecture model"},
      {"context": "Changes (Service)"},
      {"context": "Service checks"},
      {"context": "Dependency review"},
      {"context": "Advisory audit"},
       {"context": "PHPUnit"}, {"context": "Psalm"}, {"context": "Deptrac"}, {"context": "Behat"}, {"context": "Infection"},
       {"context": "Spectral Lint"}, {"context": "GraphQL Inspector"}, {"context": "symfony-checks"}, {"context": "Workflow lint"}
     ]
   }
   JSON
   ```

   `strict: true` is the setting "Require branches to be up to date before merging" of the [Merging](#merging) section.

3. Push to the pull request (or re-run its workflows) until every one of the new checks has reported on the head commit and is green. A required check that never ran shows as "Expected - Waiting for status to be reported". The names are matched exactly, so compare them with the names of the check runs in the pull request.
4. Remove the nine PHP names: send the same request as in step 2 without the three lines that name the PHP contexts. The list that remains is the table above and nothing else.
5. Check the result and keep it with the pull request:

   ```bash
   gh api repos/VilnaCRM-Org/user-service/branches/main/protection/required_status_checks --jq '.checks[].context' | sort
   ```

   The output has the 40 names of step 2 and none of the PHP ones. Then merge.
6. A repository that uses a ruleset instead of the classic protection (Settings, Rules, Rulesets) does the same in the rule "Require status checks to pass": add the new names, wait for green, remove the PHP ones.

To undo, send the contents of `required-checks-before.json` back with the same `PATCH`.

## Environments

A secret that a repository stores for all workflows is readable by any workflow file on any branch that is pushed to the repository, because the branch brings its own copy of the file. An `if:` on the ref inside the workflow is no protection: the branch edits it away. The boundary is a GitHub Environment, whose deployment-branch rule is applied by GitHub before the job starts. Create these three Environments under Settings, Environments, and store the secrets of the table in the Environment, never as repository secrets:

| Environment | Used by | Secrets | Deployment branches |
| --- | --- | --- | --- |
| `release` | job `release` of `release.yml` and of `release-image.yml` | `VILNACRM_APP_ID`, `VILNACRM_APP_PRIVATE_KEY` | selected branches: `main` only |
| `template-sync` | job `sync` of `template-sync-app.yml` | `VILNACRM_APP_ID`, `VILNACRM_APP_PRIVATE_KEY` | selected branches: `main` only |
| `coverage` | job `coverage` of `coverage.yml` | `CODECOV_TOKEN` | selected branches: `main` only |

- Set "Deployment branches and tags" to "Selected branches and tags" and add the single rule `main`. Add no tag rule.
- Required reviewers are optional. Add them to `release` when a person should approve every release; the release then waits for the approval.
- The jobs keep the condition `github.ref == 'refs/heads/main'` as defence in depth.
- No job of a pull-request workflow names an Environment, reads a secret, grants a write scope (but `security-events: write` of the SARIF upload jobs) or keeps the credentials of the checkout. `make secret-isolation` (part of `make service-checks`) checks this statically on every workflow, and fails when a job that reads a secret or keeps credentials runs in no Environment or has no `main` condition. The one job without `environment:` is the call of `service-publish.yml` ([platform.md](platform.md#workflow-callers)): the called job enters the Environment itself.

## Release identity

`release.yml` pushes a release commit and a tag to `main` with the token of a GitHub App, and then starts `release-image.yml` for the tag. That workflow builds the production image natively on `ubuntu-24.04` and `ubuntu-24.04-arm` (the arm runner is free in a public repository and a paid runner in a private one), publishes the index `linux/amd64` + `linux/arm64` to `ghcr.io/<owner>/<repository>:<version>`, signs it keylessly with cosign and attaches a provenance attestation and an SPDX SBOM attestation. It uses no cloud credential; the token of the run needs only `packages: write`. Enable "Read and write permissions" for packages of the repository if your organisation restricts them. **Required setting:** branch protection on `main` must let that App push without a pull request. In this repository the App is `vilnacrm-app`: the ruleset `main reviewed source` must list the `vilnacrm-app` GitHub App in its bypass list (classic branch protection has the equivalent allowance). Without it the release fails at its push with `GH013: Repository rule violations found for refs/heads/main`. The release commit carries `[skip ci]`, so it starts no workflow. Before anything is built, the jobs `await-ci` and `verify-ci` of `release-image.yml` run `scripts/service/release-ci-check.py`: for a release commit (only `CHANGELOG.md`, `Cargo.toml` and `Cargo.lock` changed, and in the last two only the version of the workspace) it reads the check runs of the parent commit, otherwise those of the tagged commit, and requires every check that the tables above mark "Required", from a push run on `main`, except `Pull-request title` and `Dependency review`, which run only on pull requests. CodeQL is a publication and not part of the set; Qlty is not a check of these workflows. A failed, cancelled or skipped check ends the run at once. A missing or pending check, and a failing API call, is retried: each job waits 40 minutes (a job may run 45), and after the second one the run fails; nothing is then built, pushed or signed. After the cause is fixed (for example by re-running a flaky job on `main`), start `release-image.yml` again for the tag. The two jobs need `actions: read`, `checks: read` and `contents: read` only. Creating the App, its permissions and its two secrets are described in `.github/AUTORELEASE.md`.

Without the App and its secrets the release job succeeds with a notice and nothing is released.

## Private vulnerability reporting

`SECURITY.md` tells reporters to use GitHub private vulnerability reporting on the repository. Enable it under Settings, Code security, "Private vulnerability reporting". Without it the instruction in `SECURITY.md` leads nowhere. Advisories are published as GitHub security advisories.

## Review App

`.coderabbit.yaml` configures the CodeRabbit review bot with the request-changes workflow (`reviews.request_changes_workflow: true`: the bot approves the pull request only once its comments are resolved). The file takes effect only once the CodeRabbit GitHub App is installed on the repository or its organisation; without the App the file is inert: no workflow step acts on its settings. The job `lint-repo` lints it like every YAML file, and the FR97 test below pins its content when the Bats suite runs (`make bats`, on demand); no pull-request job runs it since 2026-12-20.

The file is the PHP template's `.coderabbit.yaml` unchanged (FR97). The test "FR97: .coderabbit.yaml is the PHP template file with the request-changes workflow" of `make_general.bats` fails when the file is missing, when the line `request_changes_workflow: true` is not under `reviews:`, or when the file's SHA-256 differs from that of the PHP template's file. Change the file only together with the PHP template, and the hash in the test with it.

## Secrets and variables

| Name | Kind | Used by | When absent |
| --- | --- | --- | --- |
| `VILNACRM_APP_ID`, `VILNACRM_APP_PRIVATE_KEY` | Environment secrets (`release`, `template-sync`) | `release.yml`, `template-sync-app.yml` | the job succeeds with a notice; nothing is released or synchronised |
| `PERSONAL_ACCESS_TOKEN` | secret | `template-sync-pat.yml` | the job succeeds with a notice |
| `CODECOV_TOKEN` | Environment secret (`coverage`) | job `coverage` of `coverage.yml`, on pushes to `main` | the upload step is skipped with a notice; the coverage gate is unaffected |
| `CODE_SCANNING_ENABLED` | repository variable | `clippy-sarif-upload`, `codeql` and the scheduled `code-scanning` job | unset: published in a public repository, skipped with a notice in a private one |
| `GITHUB_TOKEN` | automatic | every workflow | not a setting; it is read-only except where a job states otherwise |

No step reads a secret in a condition. A job that needs an optional secret writes a notice to its log when the secret is missing and skips the later steps, so a repository without any of these settings stays green. `GPG_PRIVATE_KEY` and `GPG_PASSPHRASE` are not used.

Pull requests from forks and from Dependabot run with a read-only token and without secrets; the steps that need more are skipped by condition.

## Labels to create

Create these five labels. The workflows read the first three by name.

| Label | Purpose |
| --- | --- |
| `approved-config-change` | a maintainer approves a change to protected configuration; without it the job `validate-configuration` fails |
| `approved-breaking-change` | a maintainer approves a breaking change of the REST or GraphQL contract; without it the jobs `openapi-diff` and `graphql-diff` fail |
| `template_sync` | marks the pull requests opened by template sync and exempts them from the title check; the sync action creates it when it is missing |
| `bug` | applied by the bug-report issue template |
| `enhancement` | applied by the feature-request issue template |

Only maintainers should be allowed to apply the two approval labels. A label approves a change for the pull request that carries it; removing the label re-evaluates the checks.

## Code scanning

Two jobs publish findings to code scanning: `clippy-sarif-upload` (the Clippy findings) and `codeql` (CodeQL for Rust and for the workflow files), and the scheduled run repeats both. The jobs that execute the code of a pull request never publish: they hand their findings to a separate job.

The two publishing jobs are the only pull-request jobs with a write scope: `security-events: write`, next to `contents: read` and `actions: read`. They upload SARIF and nothing else: no secret, no Environment, no persisted credential. `make secret-isolation` allows exactly this scope for a job that has a CodeQL `analyze` or `upload-sarif` step and refuses any other write scope in a pull-request job.

- Leave the CodeQL "default setup" switched off. The workflow `security.yml` runs CodeQL itself, and a second setup publishes the same findings twice and conflicts with the advanced configuration.
- In a public repository code scanning is always available and nothing needs to be set.
- In a private repository that has code scanning (GitHub Advanced Security), create the repository variable `CODE_SCANNING_ENABLED` with the value `true`.
- In a private repository without code scanning leave the variable unset, or set it to `false`. The publication steps are then skipped with a notice and the jobs stay green.
- Publication is also skipped, with a notice, for pull requests from forks and from Dependabot, because their token cannot write security events.

## Governance follow-ups

The template does not ship the following. Each is a decision for the owners of a repository, and each is listed here so that none is forgotten:

- CODEOWNERS, so that reviews are requested from the right people (Dependabot has no `reviewers` key any more).
- Rulesets, as an alternative or a complement to classic branch protection, including a rule for the release identity.
- Auto-merge for pull requests whose required checks passed.
- A stale bot for abandoned issues and pull requests.
- OSSF Scorecard, to publish a supply-chain score.
- Stored performance baselines and a trend comparison of the load tests.
- An automatic issue for a failed scheduled run.
- Automatic updates of the versions in `make/tool-versions.mk` (a maintainer reviews it, see `docs/operations.md`).
