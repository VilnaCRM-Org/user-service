# Implementation readiness: user-service E14 and E33 bundle

Bundle: `specs/573-k8s-migration-e14-e33/` · Reviewed artifacts: `research.md`, `product-brief.md`,
`prd.md`, `architecture.md`, `epics.md`, `run-summary.md` · Reviewed commit: `543dac3` (author draft) ·
Date: 2026-12-06.

Reviewer: an independent review agent (Claude Opus 5.5, run as a separate subagent by the orchestrator) that
did not write any part of the bundle. It re-verified the bundle against the user-service tree at `543dac3`,
the org bundle `specs/issue-307-k8s-native-platform/` (migration strategy, PRD, architecture, epics, org
readiness report), the php-backend-sdlc plugin planning contract (`commands/sdlc-plan.md`) and the
repository skill `bmad-autonomous-planning`. This closes condition C1.

## 1. Verdict

**READY WITH CONDITIONS** (plugin readiness verdict: **PASS**). The one blocking finding and all six major
findings are fixed in the bundle files; one major finding (IR-U02) leaves a product decision, OQ-7, that must
be answered before S33.5 starts. Conditions C2 to C4 below stay open with named owners and do not block the
start of implementation (S21.1 in P0, S33.1 in P3).

| Condition                                                                                                                                                           | Owner                         | State                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- | --------------------------- |
| C1 Independent review by a subagent that did not write the bundle, with blocking findings fixed                                                                     | orchestrator                  | **closed** by this review   |
| C2 Maintainers confirm the repo readings F1 (guard form), F2 (empty-value rule), F12 (no ULID type) and the dependency additions so the org `epics.md` can be fixed | maintainers                   | open; list in section 6     |
| C3 Maintainer approves the protected-config steps (`deptrac.yaml` layers, removal of `Aws`, ECR publish retirement) when their stories start                        | maintainers                   | open, later (S14.4 onwards) |
| C4 OQ-7 answered: may the ORM cascade-delete tokens of a removed OAuth client if B19 shows they still validate today                                                | maintainers and product owner | open; due before S33.5      |

## 2. What was verified against the code

| Claim                                                                                             | Evidence at `543dac3`                                                                                                                                                                                                                                                   | Result                                                             |
| ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| F1 no version column; compare-and-swap is a guarded conditional write                             | no `version` in `config/doctrine/**`; `markAsRotatedIfActive`, `markGraceUsedIfEligible`, `markAsUsedIfUnused` are `updateOne()` with guard predicates, `consumeIfActive` is a guarded `remove()`; callers at `RefreshTokenCommandHandler` lines 197 and 260            | confirmed; nuance IR-U05, IR-U11                                   |
| F2 partial unique index is a non-empty filter, not soft delete                                    | `User.mongodb.xml`: unique `normalizedEmail` with `exists true` and `gt ''`; no `deletedAt` or soft-delete anywhere in `src/` or `config/`                                                                                                                              | confirmed                                                          |
| F3 `/healthz` allow-listed but unrouted                                                           | `config/packages/security.yaml` line 14 and `config/services.yaml` line 374 (`PublicAccessResolver` pattern); no controller, route, API Platform resource or Caddy handler serves it; `/api/health` is `config/api_platform/resources/HealthCheck.yaml`                 | confirmed                                                          |
| F4 no ORM paginator                                                                               | `api_platform.doctrine: false`; the only paginator is `ArrayPaginator` in `UserCollectionProvider`                                                                                                                                                                      | confirmed                                                          |
| F6 `ClientManager::remove` orphans tokens                                                         | `remove()` then `flush()`; `reference-one ... store-as="id"` with no cascade in any mapping                                                                                                                                                                             | confirmed; consequence IR-U02                                      |
| F10 ODM recovers with `detach`/`clear`                                                            | `detach` at `MongoDBUserRepository` line 57, `clear()` in its batch path, `clear(Class)` in three repositories, `refresh()` in `AuthorizationCodeManager`                                                                                                               | confirmed                                                          |
| Runtime facts (PHP 8.4, Symfony 7.4, FrankenPHP 1.4, ODM 2.10, ORM 3.3, DBAL 4.4.3, no pdo_pgsql) | `composer.json`, `composer.lock`, `Dockerfile`                                                                                                                                                                                                                          | confirmed                                                          |
| Counts: 12 mapping files, 22 workflows, 565 unit, 31 integration, 29 feature files                | file counts                                                                                                                                                                                                                                                             | confirmed                                                          |
| ODM-touching source files                                                                         | `grep -rlin 'mongo\|DocumentManager\|ODM' src` gives 27, not 23                                                                                                                                                                                                         | corrected (IR-U09)                                                 |
| Messaging, supervisord, SQS client wiring, EMF wiring line numbers                                | `messenger.yaml` (4 transports, 2 failure transports, 3 retries, 60 s), `supervisord.conf` (10 procs), `services.yaml` lines 211 to 230, 406, 557 to 576                                                                                                                | confirmed                                                          |
| Profile facts (F11)                                                                               | `.claude/php-sdlc.yml` lines 13, 14, 77                                                                                                                                                                                                                                 | confirmed                                                          |
| Org inheritance: 30 stories, ids, titles, sizes, dependencies                                     | script over both `epics.md` files                                                                                                                                                                                                                                       | 30 of 30; sizes equal; only the four repo-level extra edges differ |
| Dependencies acyclic                                                                              | DFS over org plus repo-level edges                                                                                                                                                                                                                                      | acyclic                                                            |
| Every story has Given/When/Then AC                                                                | 30 `AC:` blocks, each with Given, When and Then                                                                                                                                                                                                                         | pass                                                               |
| Every US-FR covered by a story; every US-FR and US-NFR mapped to an org FR or NFR                 | script over `prd.md` and `epics.md`                                                                                                                                                                                                                                     | pass after IR-U15                                                  |
| Waves equal the org P3 and P0 tables for user-service                                             | org `epics.md` P0 and P3 wave tables                                                                                                                                                                                                                                    | pass; effective shifts recorded (IR-U03)                           |
| No contradiction of the org strategy                                                              | PostgreSQL 19 on CNPG, Pooler in transaction mode for PHP, Kafka (compose KRaft broker) instead of SQS, `vilna-service` chart, Argo Rollouts canary, cosign and GHCR digest, `deploy/prod` promotion, OpenFeature with GO Feature Flag (OFREP default), VictoriaMetrics | consistent                                                         |

## 3. Findings of the independent review

| ID     | Severity | Finding                                                                                                                                                                                                                                                                        | Status                                                                                                                                                                                                                      |
| ------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| IR-U01 | BLOCKING | S33.11 put `mongodb/mongodb` in an "isolated Composer group" (Composer has none) and a `MongoDB\` reader in `src/`, while S33.10 gates fail on any `mongodb/*` in `composer.json` and any `MongoDB\` in `src/`; S33.10's AC could not be met while the A1-false tooling exists | **fixed**: `US-ADR-14`, T33.11.1, the S33.11 sequencing note, T33.10.1 and T33.10.7 now use `require-dev`, a `legacy_migration` image stage, a `legacy` Symfony environment and a three-file gate allow-list                |
| IR-U02 | MAJOR    | `US-ADR-2` prejudged B19 ("after `ClientManager::remove` a token no longer validates") although S33.1 must pass on ODM and S33.5 must pass unchanged; if orphan tokens validate today, `ON DELETE CASCADE` is an unacknowledged behaviour change against US-NFR-2              | **fixed** in the bundle (`US-ADR-2` made conditional, F14, OQ-7, B19); decision **open** as C4 (maintainers and product owner, before S33.5)                                                                                |
| IR-U03 | MAJOR    | S14.3 writes the outbox row in the aggregate's PostgreSQL transaction, but aggregates reach PostgreSQL only in S33.4, and the org places both in wave 4 without an edge                                                                                                        | **fixed**: S14.3 header and the architecture dependency map add S33.4 as a repo-level dependency; S14.3 slides to wave 5, S14.5 to 6, no critical-path effect; org change listed (section 6)                                |
| IR-U04 | MAJOR    | S33.7 (CronJob template) and S33.12 (import Job template) edit `deploy/chart/` which only S14.7 creates; undeclared dependency                                                                                                                                                 | **fixed**: repo-level edge S14.7 before the chart parts; the S33.7 command may merge first                                                                                                                                  |
| IR-U05 | MAJOR    | `US-ADR-3` said the identity map is cleared after every guarded write "exactly as the ODM code does"; the code clears only after the bulk writes, syncs the managed `RecoveryCode` after `markAsUsedIfUnused`, and leaves the other guards untouched                           | **fixed**: research 3.5, `US-ADR-3`, new matrix row B25, T33.1.3 and T33.8.2 references                                                                                                                                     |
| IR-U06 | MAJOR    | behaviour matrix incomplete: multi-row reads without a sort (`AuthSession`/`RecoveryCode` `findByUserId`, refresh tokens by session, `ClientManager::list`, `findByEmails`) rely on MongoDB natural order, which PostgreSQL does not guarantee; `saveBatch` missing from B11   | **fixed**: B26 added, B11 extended, T33.1.4 and T33.4.2 references                                                                                                                                                          |
| IR-U07 | MAJOR    | estimate reconciliation (43 days against 3 to 4 weeks) did not record that the org readiness report already accepted the gap as IR-17 with the S21.6 and S0.7 condition                                                                                                        | **fixed**: reconciliation row in `epics.md` section 5; see section 5 below                                                                                                                                                  |
| IR-U08 | MINOR    | "critical path 31 matches the org 31"; the org P3 critical path is 32 because it ends with S0.11                                                                                                                                                                               | **fixed** (`epics.md` section 4)                                                                                                                                                                                            |
| IR-U09 | MINOR    | ODM-touching source files are 27, not 23; the list omitted `MongoDBWriteResultCounter.php`                                                                                                                                                                                     | **fixed** (research 3.6 and 6)                                                                                                                                                                                              |
| IR-U10 | MINOR    | RF-5 claimed no new directory; the plan creates `migrations/`, `deploy/`, `contracts/` and several test directories (none is a class-type directory under `src/`)                                                                                                              | **fixed**: convention in `epics.md`; acknowledgement per first-creating PR                                                                                                                                                  |
| IR-U11 | MINOR    | guard result described as the match count; `MongoDBWriteResultCounter` returns modified or deleted counts (equal for these guards)                                                                                                                                             | **fixed** (research 3.5)                                                                                                                                                                                                    |
| IR-U12 | MINOR    | wrong file lists: T33.1.9 (Behat files), T33.4.5 ("12 MongoDB\*Test" is 11 files plus `CachedUserRepositoryTestCase`), T33.8.3 (a `MongoDBWriteResultCounterTest` that does not exist)                                                                                         | **fixed**                                                                                                                                                                                                                   |
| IR-U13 | MINOR    | org S21.3 AC names "a ULID and a UUID custom type"; user-service has no ULID type                                                                                                                                                                                              | **fixed** in the bundle (F12, S21.3 AC note); org change listed                                                                                                                                                             |
| IR-U14 | MINOR    | org S14.6 traces FR-58 and FR-75 but implements FR-52; the org FR-52 traceability row omits S14.6                                                                                                                                                                              | **accepted** in the bundle (PRD maps US-FR-10 to FR-52); org change listed                                                                                                                                                  |
| IR-U15 | MINOR    | PRD mapping: US-NFR-1 cited NFR-28 (pin file and layouts) instead of NFR-29 only; US-NFR-2 cited only risk R4; NFR-28 had no repo requirement; seven secondary FR references missing from story headers                                                                        | **fixed** (`prd.md`, story headers marked "contributes to")                                                                                                                                                                 |
| IR-U16 | MINOR    | T14.4.1 said half-day spike, research and readiness one day                                                                                                                                                                                                                    | **fixed** (one day)                                                                                                                                                                                                         |
| IR-U17 | MINOR    | plugin contract shape: `sdlc-plan` names `brief.md`, `epics-stories.md`, `readiness.md`, a PASS/FAIL verdict, independent/dependent stories and `> Assumption:` lines; the repo skill requires a Subagent Execution Log and validation rounds in `run-summary.md`              | **fixed** for verdict, independence rule (`epics.md` section 4) and run summary; **accepted** for file names and assumption form (repository rules win over the plugin per the governance block; defaults are OQ-1 to OQ-7) |
| IR-U18 | MINOR    | the previous coverage table attributed FR-53 to S14.12 (not an org trace) and omitted S14.6 under FR-75                                                                                                                                                                        | **fixed** (section 4)                                                                                                                                                                                                       |
| IR-U19 | MINOR    | brief R39 said 82 days sit on the P3 critical path and counted an early start                                                                                                                                                                                                  | **fixed** (31 days; early start not counted, as org R39)                                                                                                                                                                    |
| IR-U20 | MINOR    | architecture diagram showed three worker Deployments; `US-ADR-13` has four (outbox relay)                                                                                                                                                                                      | **fixed**                                                                                                                                                                                                                   |

Totals: 1 BLOCKING (fixed), 6 MAJOR (6 fixed in the bundle; the IR-U02 decision remains open as C4),
13 MINOR (11 fixed, 2 accepted). Author findings RF-1 to RF-8 were re-checked and stand; RF-5 is
superseded by IR-U10.

## 4. Requirement to story coverage

| Org requirement | Repo requirements                               | Stories                        |
| --------------- | ----------------------------------------------- | ------------------------------ |
| FR-52           | US-FR-10, US-FR-34                              | S14.6, S28.2                   |
| FR-53           | US-FR-16 (refines; org traces S14.12 to FR-75)  | S14.12                         |
| FR-54           | US-FR-7, US-FR-9                                | S14.4, S14.5                   |
| FR-58           | US-FR-1 to US-FR-14                             | S14.1 to S14.10                |
| FR-65           | US-FR-30 to US-FR-33 (and US-FR-23 to US-FR-26) | S21.1, S21.2, S21.3, S21.5     |
| FR-66           | US-FR-18 to US-FR-27, US-NFR-2                  | S33.1 to S33.10, S14.9         |
| FR-73           | US-FR-14, US-FR-15, US-FR-28, US-FR-29          | S14.10, S14.11, S33.11, S33.12 |
| FR-75           | US-FR-16, US-FR-17                              | S14.6, S14.12, S14.13          |
| NFR-21          | US-NFR-9                                        | S14.13                         |
| NFR-28          | US-FR-11                                        | S14.7, S14.13                  |

| Repo NFR                          | Where it is verified                                                         |
| --------------------------------- | ---------------------------------------------------------------------------- |
| US-NFR-1 gates not lowered        | definition of done of every story; S33.10, S14.9 full `make ci`              |
| US-NFR-2 behaviour parity         | S33.1 matrix B1 to B26, S33.5, openapi-diff, GraphQL inspector, Schemathesis |
| US-NFR-3 zero downtime            | S14.8 (PreSync, expand-only lint), S14.13                                    |
| US-NFR-4 data isolation           | S21.5 T21.5.5, S14.13 egress                                                 |
| US-NFR-5 supply chain             | S14.7 workflows, S14.1 image test and Trivy, S14.3 multi-arch build          |
| US-NFR-6 secrets                  | S14.1 T14.1.5, S14.10                                                        |
| US-NFR-7 hardening                | S14.1, S14.7 admission fixtures, S14.13 egress                               |
| US-NFR-8 observability            | S14.4                                                                        |
| US-NFR-9 performance and capacity | S14.13, `make memory-tests` in S33.4 and S33.10                              |
| US-NFR-10 portability             | S14.5 `no-aws-check`                                                         |
| US-NFR-11 security non-regression | S33.1 pinning, S14.3 event schema PII test                                   |
| US-NFR-12 reversibility           | S33.12, S14.11                                                               |
| US-NFR-13 shard-ready             | S33.2 T33.2.4                                                                |
| US-NFR-14 governance              | conventions in `epics.md`, protected tasks marked                            |

## 5. Effort reconciliation with the org plan

The strategy (5.4, section 8 and FR-65) sizes E33 at 3 to 4 engineer-weeks (15 to 20 days); the org
`epics.md` and this bundle plan 43 engineer-days (S33.1 to S33.10: 35 days; S33.11 and S33.12, the A1-false
tooling and rehearsal: 8 days). The org readiness report already records this gap as IR-17 (MAJOR, accepted
with condition: S21.6 reconciles the story sizes with the confirmed estimate and S0.7 tells the product
owner at the P0 exit). This review confirms the bottom-up view supports 43, not 15 to 20: the test rewrite
alone touches about 60 files under 100 percent line coverage and MSI 100. Recorded reconciliation: 43 days
is the planning number; 3 to 4 weeks remains the strategy figure until S21.6; no scope is added or dropped
here. Schedule effect: the user-service part of the P3 critical path is 31 days (org 32 including S0.11),
inside the 7 to 9 week phase; the repo-level edges add no critical-path days.

## 6. Findings the org epics must change (for bootstrap-infrastructure#311, condition C2)

| Org story or item                         | Change                                                                                                                                                                          | Source      |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| S33.8 (title, story, both AC), S21.3 AC 1 | "`UPDATE ... WHERE version = ?`" becomes "`UPDATE ... WHERE <guard predicate>`, zero affected rows is the conflict"; also strategy step 7, E33 row, R4, FR-65 and FR-66 wording | F1          |
| S33.6 AC 2, S21.2 AC 1                    | replace the soft-delete scenario ("non-deleted rows", "a soft-deleted user") with the empty-value rule                                                                          | F2          |
| S21.3 AC 2                                | "a ULID and a UUID custom type" becomes "the UUID type and a list type (scopes)"                                                                                                | F12, IR-U13 |
| S21.5 (and FR-65)                         | the API Platform ORM paginator case is not applicable to user-service (`doctrine: false`, `ArrayPaginator`)                                                                     | F4          |
| S14.7, S14.13                             | S14.7 adds `ci.yml`, `publish.yml`, `promote.yml`; the retirement of `publish-poc-images.yml` and the POC publisher is a task (S14.13)                                          | F7, RF-6    |
| S14.2                                     | add dependency S33.3                                                                                                                                                            | RF-1        |
| S14.3                                     | add dependency S33.4                                                                                                                                                            | F13, IR-U03 |
| S33.7, S33.12                             | add dependency S14.7 (chart templates)                                                                                                                                          | IR-U04      |
| S14.6 and the FR-52 traceability row      | add trace FR-52                                                                                                                                                                 | IR-U14      |

No org change is needed for F3, F6, F10 or the estimate (IR-17 already covers it).

## 7. Open risks carried into implementation

| ID           | Risk                                                                                                    | Owner story   |
| ------------ | ------------------------------------------------------------------------------------------------------- | ------------- |
| R4, US-R2    | the pinning suite is only as good as its matrix (appendix A, B1 to B26); B19 and B23 are observed first | S33.1         |
| US-R1        | worker-mode manager lifecycle                                                                           | S33.4         |
| US-R3        | Pooler and migrator behaviour unknown until S21.5                                                       | S21.5         |
| US-R4        | outbox latency on registration                                                                          | S14.3, S14.13 |
| R39          | schedule: 43 days against 3 to 4 weeks, accepted as org IR-17, reconciled by S21.6                      | S21.6         |
| OQ-1 to OQ-7 | recorded in `product-brief.md`, each with a default; OQ-7 must be answered before S33.5                 | named stories |

## 8. Author findings fixed during authoring (re-checked by this review)

| ID   | Finding                                                                   | Fix                                                                             |
| ---- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| RF-1 | S14.2 needs the PostgreSQL idempotency table but the org lists only S13.3 | repo-level extra dependency S33.3                                               |
| RF-2 | Behat contexts used ODM directly                                          | T33.1.9 (file list corrected by IR-U12)                                         |
| RF-3 | hybrid state between S33.4 and S33.5                                      | transitional topology in `epics.md` section 2                                   |
| RF-4 | new vendor namespaces uncovered for `deptrac --fail-on-uncovered`         | T14.4.8, T14.6.4, T14.5.5 **[protected]**                                       |
| RF-5 | new class-type directories need approval                                  | no new class-type directory under `src/`; other new directories listed (IR-U10) |
| RF-6 | org S14.7 omits the workflows and the ECR retirement                      | T14.7.6 and T14.13.4                                                            |
| RF-7 | non-root cannot bind 80                                                   | listener 8080, management 9090                                                  |
| RF-8 | S33.6 soft-delete AC does not apply                                       | empty-value rule (F2)                                                           |

## 9. Recommendation

Proceed with the planning-only PR. Implementation order is the wave plan in `epics.md` section 4 with the
effective shifts noted there, one pull request at a time, starting with S21.1 in P0 and S33.1 in P3. Answer
OQ-7 (C4) before S33.5, and file the section 6 list against bootstrap-infrastructure#311 (C2).
