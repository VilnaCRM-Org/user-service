# Extending the service

This guide is for a maintainer of the user service who adds a bounded context, a Make target or a repository setting. The service started from the VilnaCRM Rust service template and still receives its template-owned files through the template sync; section 4 lists the files the service owns and extends.

## 1. Identity of the service

The package identity is the `[workspace.package]` table of the root `Cargo.toml`: `description` feeds the OpenAPI title, `repository` the contact URL and `version` the release number, which the release job bumps. After a change, regenerate the contract snapshots (`make generate-openapi-spec`). The planning bundle of the rewrite is `specs/621-rust-rewrite/`.

## 2. Add a bounded context

```bash
make new-context group=<group> context=<context>
```

The command creates `crates/<group>/<context>/{domain,application,infrastructure}`, registers the three crates in the workspace, refreshes `Cargo.lock` and prints the next steps. Both names must be lower-case words separated by hyphens; the names `shared`, `service`, `xtask`, `test-support` and `e2e-tests` are reserved. The command refuses, before it writes anything, a context name that already exists: as a directory directly below `crates/` or in any group, as a registered member whose package is named `<context>-<layer>`, or as a layer directory inside a directory of that name. The new crates pass the architecture and crate-isolation gates without an edit to a protected file.

Then wire the context into the service:

1. Add `[workspace.dependencies]` path entries for the new crates when the first crate depends on them.
2. Write the code layer by layer (domain, application, infrastructure) and put its fakes in `test-support`.
3. Wire it in the `service` crate: adapters in `Adapters`, handlers in `bootstrap::router`, a state field in `AppState`, its router in `openapi::api_router` and its GraphQL roots in `graphql::schema`.
4. Add the components to `workspace.dsl`; until then the architecture-model gate fails.
5. Add a migration with `make create-migration name=<snake_case_description>`, apply it with `make migrate`, run `make sqlx-prepare` and commit `.sqlx/` with the migration.
6. Regenerate the contract snapshots with `make generate-openapi-spec` and `make generate-graphql-spec` in the same change.

`architecture.toml` and every other protected item stay untouched, except for the labelled change below.

## 3. Where a service adds its own Make targets

Never edit the template's Makefile for service targets, because the sync would overwrite the edit. Define them in the file make/service.mk, which the `Makefile` loads with `-include`, and document them in docs/make-targets-service.md. The template ships neither file, so a sync cannot change them. Likewise, list the jobs of the pull-request workflows that your service adds in docs/repository-settings-service.md, in the table format of docs/repository-settings.md and with a column that says whether each job is a required check. The template ships no such file, so a sync cannot change it, and the repository invariants (rule (d) of `make validate-invariants`) accept a job that is listed in either document. The documentation check reads the target reference of the template and this second reference, and requires every target to appear in `make help` and in one of the two documents.

## 4. Template-owned files a service extends

A service adds to these files, and the template sync ignores them so that the additions survive. When the template changes one of them, apply the change by hand from the sync guide.

| File | What a service adds |
| --- | --- |
| `.env`, `.env.test`, `docs/environment.md` | the variables of its own adapters and their reference entries |
| `docs/adr/` | its own decision records |
| `.github/dependabot.yml` | ecosystems and ignore rules |
| `.claude/skills/README.md` | the index lines of its own skills |
| `architecture.toml` | third-party crates on a layer's allow-list (a labelled change) |
| `deny.toml`, `.trivyignore`, `.gitleaksignore`, `_typos.toml`, `.cargo/mutants.toml` | dated exceptions: advisories and licences, image findings, scan fingerprints, accepted words, equivalent mutants |
| `crates/internal/health-check/domain/src/value_object/dependency.rs` and `crates/internal/health-check/infrastructure/src/probe.rs` | a dependency and the module declaration of its probe; a probe that needs a new client crate also changes `crates/internal/health-check/infrastructure/Cargo.toml`, which the template synchronises, so list that file by its full path in your `.templatesyncignore` in the same pull request, or the next sync removes the dependency |
| `crates/service/Cargo.toml` and the bootstrap, command-line, configuration, routes, OpenAPI and GraphQL schema modules of that crate | wiring, commands, configuration, routes and schema roots of its contexts |
| `tests/support/`, `tests/e2e/` | test doubles, world and step definitions |
| `crates/service/src/http/router/tests.rs` and `crates/service/tests/integration/{bootstrap,migrate,serve,panic}.rs` | the tests that construct `Adapters` and call the routes, the table and the migration of the example context; keep them in step with your wiring |
| files changed through an extension seam (see `docs/extension-seams.md`) | the change the seam describes; the template does not ignore these files, so add each synchronised path you change, in full from the root of the repository, to your `.templatesyncignore` in the same pull request and apply later template changes to it by hand |

`Makefile` and `docs/make-targets.md` are synchronised, not ignored; a service adds targets through the fragment of section 3 instead.

## 5. Secrets, variables and labels to create

| Name | Kind | Used by | When absent |
| --- | --- | --- | --- |
| `VILNACRM_APP_ID`, `VILNACRM_APP_PRIVATE_KEY` | secrets | the release workflow and the App flavour of the template sync | the job succeeds with a notice; nothing is released or synchronised |
| `PERSONAL_ACCESS_TOKEN` | secret | the token flavour of the template sync | the job succeeds with a notice |
| `CODECOV_TOKEN` | secret | the tests workflow | the upload is skipped with a notice; the coverage gate is unaffected |
| `CODE_SCANNING_ENABLED` | repository variable | code-scanning publication | unset: published in a public repository, skipped in a private one; `true` enables it in a private repository that has code scanning; `false` switches it off |
| `approved-config-change`, `approved-breaking-change` | labels | the change-control workflow | the gate fails on a protected or a breaking change |
| `template_sync` | label | the sync workflows | created by the sync action |
| `bug`, `enhancement` | labels | the issue templates | GitHub defaults |

The release App needs Contents, Pull requests and Workflows (read and write) and Metadata (read), and must be allowed to push to `main` in the branch protection. `docs/repository-settings.md` lists the required status checks and the other repository settings.

## 6. Choose one sync flavour

The template ships two workflows that merge template changes into your repository through a pull request labelled `template_sync`:

| Flavour | Credentials | Schedule | Guide |
| --- | --- | --- | --- |
| App | `VILNACRM_APP_ID` and `VILNACRM_APP_PRIVATE_KEY` | Mondays | `TEMPLATE_SYNC_APP.md` in the `.github` directory |
| Token | `PERSONAL_ACCESS_TOKEN` (fine-grained: Contents, Pull requests and Workflows read and write; Metadata read) | the first of each month | `TEMPLATE_SYNC_PAT.md` in the `.github` directory |

Keep one and delete the other workflow (`template-sync-app.yml` or `template-sync-pat.yml` in `.github/workflows`) and its guide, and add the deleted paths to `.templatesyncignore`: the sync would otherwise restore them. Write each with its directory, because every line of that file is a git pathspec from the root of the repository and a bare file name is a file at the root only (the guides describe the format). This document and both guides name the two flavours by bare file name, and the guide that stays is synchronised from the template, so nothing needs editing for the documentation check to pass after the deletion. When both App secrets exist the token flavour skips itself with a notice. A sync that changes protected configuration needs the label `approved-config-change`. The guides also list the template changes that do not propagate because their files are ignored, and say that a file the template deletes or renames is not removed from your repository.

## 7. Check the result

```bash
make doctor
make bootstrap
make ci-full
```

`make ci-full` runs every gate (`make ci` is the fast local subset without the delivery stage); the ordered list is in the verification section of [`AGENTS.md`](../AGENTS.md#verification). A change that passes it meets every gate of the service.
