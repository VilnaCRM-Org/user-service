# Repository settings

A repository created from this template starts with the files, workflows and gates, but a few settings live in the hosting platform and cannot be committed. This document lists what a maintainer applies once, in the settings of the repository or of the organisation. Nothing here is checked by a gate except the job names of the pull-request workflows: `make validate-invariants` fails when a job of a pull-request workflow is missing from the tables below.

A service that adds pull-request workflows of its own lists their jobs in a second document, docs/repository-settings-service.md, in the same table format. The template does not ship that file, so a sync never touches it, while this document is replaced by the template's copy on every sync. `make validate-invariants` accepts a job that is listed in either document.

## Contents

- [Required status checks](#required-status-checks)
- [Merging](#merging)
- [Release identity](#release-identity)
- [Private vulnerability reporting](#private-vulnerability-reporting)
- [Review App](#review-app)
- [Secrets and variables](#secrets-and-variables)
- [Labels to create](#labels-to-create)
- [Code scanning](#code-scanning)
- [Governance follow-ups](#governance-follow-ups)

## Required status checks

Every workflow below runs on pull requests to `main`. A push to `main` does not repeat them: Quality, Tests, Contracts, Security and Multi-arch run on `main` every night at 20:00 UTC instead, which also saves the build caches. A job with several gates has one step for each, and every step runs even after another one failed. The mutation tests (G15) and the Bats suite (G16) run only at night, in `scheduled.yml`. The tables name every job by its id, with the check name that GitHub shows in brackets. Mark the jobs in the column "Required" as required status checks of the branch protection of `main`.

A job that is skipped counts as passing for a required check. This is intended for a documentation-only change: jobs that depend on the change detection (the "code" jobs) are skipped for a documentation-only change. Every job is a "code" job except the `changes` job itself, the aggregator `multi-arch` (it always runs and passes when its matrix was skipped), and `security-policy`, `repository-checks` and `change-control`, which run for every change. The title step of `change-control` is skipped for Dependabot pull requests and for pull requests labelled `template_sync`. A job that has nothing to do reports why in its log.

The `changes` job of each workflow is a required check too, under a name of its own ("Changes (Quality)", "Changes (Tests)" and so on). This is what makes a failure of the change detection block the merge: when `changes` fails or is cancelled, every code job that needs it is skipped, and the skipped jobs would count as passing, so the red `changes` check is the only signal left. The names are unique because a required check is matched by name: checks that are all called "Changes" would be satisfied by any one of them.

`e2e-tests` and `image-checks` are the slow checks. On a draft their first step fails at once, because a skipped check would count as passed; they run when the pull request is marked ready for review.

The matrix job `native-image` has an aggregator job with a fixed name. The aggregator is the required check, because the names of the matrix jobs depend on the runners: mark `multi-arch`, never `native-image`.

### `quality.yml` (Quality)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Quality) | none (decides which jobs run) | yes |
| `static-analysis` | Static analysis | G1, G2, G3, G5, G8 | yes |
| `clippy-sarif-upload` | Static-analysis findings upload | none (publication) | no |
| `service-checks` | Service checks | G4, G6, G17, G27 | yes |
| `crate-isolation` | Crate isolation | G29 | yes |
| `query-metadata` | Persistence query metadata | G30 | yes |

### `tests.yml` (Tests)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Tests) | none | yes |
| `tests` | Tests and coverage | G11, G12, G14 | yes |
| `e2e-tests` | End-to-end tests | G13 | yes |

### `contracts.yml` (Contracts)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Contracts) | none | yes |
| `image-checks` | Image checks | G21, G22 | yes |

### `change-control.yml` (Change control)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `change-control` | Change control | G19, G20, G25, G28 | yes |

### `security.yml` (Security)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Security) | none | yes |
| `security-policy` | Security policy | G7, G9 | yes |
| `codeql` | CodeQL | none (publication) | no |

### `repository.yml` (Repository)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `repository-checks` | Repository checks | G18, G23, G24, G26, G31, G32, G33, G34 | yes |

### `multi-arch.yml` (Multi-arch)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `changes` | Changes (Multi-arch) | none | yes |
| `native-image` | Native image (ubuntu-24.04), Native image (ubuntu-24.04-arm) | G35, G36, G10 (one architecture) | no |
| `multi-arch` | Multi-architecture image | G35, G36, G10 (aggregator) | yes |

### `service-ci.yml` (service-ci)

| Job | Check name | Gate | Required |
| --- | --- | --- | --- |
| `release` | release / Release shape | only the release App changes `deploy/chart/release.yaml` | yes |

`publish.yml` runs on a push to `main` only. Its jobs `release` and `smoke` have no pull-request check.

### Deployment settings

A service that publishes creates the environment `publish`, restricted to `main`, holding `COSIGN_PRIVATE_KEY` and `COSIGN_PASSWORD`. A service that publishes leaves the release App unset ([known limitation](deployment.md#publish)). Protect `main` with a ruleset that requires the checks above and allows the release App to merge, and protect the deploy/prod branch and the prod/ tags so that only that App writes them (the release guide of bootstrap-infrastructure).

The jobs that are not required have a reason:

- `native-image` is one architecture; its aggregator `multi-arch` fails when either fails.
- `clippy-sarif-upload` and `codeql` publish findings to code scanning. They are not gates, and they are skipped where code scanning is not available (see [Code scanning](#code-scanning)).

The workflows `release.yml`, `template-sync-app.yml`, `template-sync-pat.yml`, `scheduled.yml` and `nightly-alert.yml` do not run on pull requests, so they have no status check. `scheduled.yml` runs the mutation and Bats suites every night at 20:00 UTC when `main` changed since they last passed, and the clean clone, the security gates, code scanning and the development container every Monday. When a scheduled run on `main` fails, `nightly-alert.yml` opens one issue for it, or comments on the open one, and closes it after the next green run. A run of `scheduled.yml` started by hand runs everything and touches no issue.

## Merging

- Allow squash merging and disable merge commits and rebase merging.
- Set the default commit message of a squash merge to "Pull request title and description". The check of the pull-request title (gate G28) validates the title in the form `type(#issue): subject`, and the release reads the squashed commit on `main`. The settings that start with "Pull request title" use the checked title as the subject; "Default message" does not, and then the release version is derived from text that nobody checked. With "Pull request title and description" a `BREAKING CHANGE:` footer written as the last paragraph of the pull-request description becomes the body of the squash commit, which the release reads.
- Require branches to be up to date before merging, so that the required checks ran on the merged result.
- Delete head branches after merge.

## Release identity

`release.yml` pushes a release commit and a tag to `main` with the token of a GitHub App. Branch protection on `main` must let that App push without a pull request: add the App to the list of identities that may bypass the pull-request requirement, or the equivalent allowance of your protection model. The release commit carries `[skip ci]`, so it starts no workflow. Creating the App, its permissions and its two secrets are described in `.github/AUTORELEASE.md`.

Without the App and its secrets the release job succeeds with a notice and nothing is released.

## Private vulnerability reporting

`SECURITY.md` tells reporters to use GitHub private vulnerability reporting on the repository. Enable it under Settings, Code security, "Private vulnerability reporting". Without it the instruction in `SECURITY.md` leads nowhere. Advisories are published as GitHub security advisories.

## Review App

`.coderabbit.yaml` configures the CodeRabbit review bot with the request-changes workflow (`reviews.request_changes_workflow: true`: the bot approves the pull request only once its comments are resolved). The file takes effect only once the CodeRabbit GitHub App is installed on the repository or its organisation; without the App the file is inert: no workflow step acts on its settings. The job `repository-checks` lints it like every YAML file, and the FR97 test below, which runs in the nightly job `bats-group` (group `surface`), pins its content.

The file is the PHP template's `.coderabbit.yaml` unchanged (FR97). The test "FR97: .coderabbit.yaml is the PHP template file with the request-changes workflow" of `make_general.bats` fails when the file is missing, when the line `request_changes_workflow: true` is not under `reviews:`, or when the file's SHA-256 differs from that of the PHP template's file. Change the file only together with the PHP template, and the hash in the test with it.

## Secrets and variables

| Name | Kind | Used by | When absent |
| --- | --- | --- | --- |
| `VILNACRM_APP_ID`, `VILNACRM_APP_PRIVATE_KEY` | secrets | `release.yml`, `template-sync-app.yml` | the job succeeds with a notice; nothing is released or synchronised |
| `PERSONAL_ACCESS_TOKEN` | secret | `template-sync-pat.yml` | the job succeeds with a notice |
| `CODECOV_TOKEN` | secret | job `tests` | the upload step is skipped with a notice; the coverage gate is unaffected |
| `CODE_SCANNING_ENABLED` | repository variable | `clippy-sarif-upload`, `codeql` and the scheduled `code-scanning` job | unset: published in a public repository, skipped with a notice in a private one |
| `SERVICE_PUBLISH_ENABLED` | repository variable | `publish.yml` | every publish job is skipped |
| `COSIGN_PRIVATE_KEY`, `COSIGN_PASSWORD` | secrets of the environment `publish` | `publish.yml` | the publish fails before it builds |
| `GITHUB_TOKEN` | automatic | every workflow | not a setting; it is read-only except where a job states otherwise |

No step reads a secret in a condition. A job that needs an optional secret writes a notice to its log when the secret is missing and skips the later steps, so a repository without any of these settings stays green. `GPG_PRIVATE_KEY` and `GPG_PASSPHRASE` are not used.

Pull requests from forks and from Dependabot run with a read-only token and without secrets; the steps that need more are skipped by condition.

## Labels to create

Create these five labels. The workflows read the first three by name.

| Label | Purpose |
| --- | --- |
| `approved-config-change` | a maintainer approves a change to protected configuration; without it the job `change-control` fails |
| `approved-breaking-change` | a maintainer approves a breaking change of the REST or GraphQL contract; without it the job `change-control` fails |
| `template_sync` | marks the pull requests opened by template sync and exempts them from the title check; the sync action creates it when it is missing |
| `bug` | applied by the bug-report issue template |
| `enhancement` | applied by the feature-request issue template |

Only maintainers should be allowed to apply the two approval labels. A label approves a change for the pull request that carries it; removing the label re-evaluates the checks.

## Code scanning

Two jobs publish findings to code scanning: `clippy-sarif-upload` (the Clippy findings) and `codeql` (CodeQL for Rust and for the workflow files), and the scheduled run repeats both. The jobs that execute the code of a pull request never publish: they hand their findings to a separate job.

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
