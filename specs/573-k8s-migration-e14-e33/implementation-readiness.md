# Implementation readiness: user-service E14 and E33 bundle

Bundle: `specs/573-k8s-migration-e14-e33/` · Reviewed artifacts: `research.md`, `product-brief.md`,
`prd.md`, `architecture.md`, `epics.md`, `run-summary.md` · Reviewed commits: `543dac3` (author draft), rebaselined to `7b81574` (section 2a) ·
Date: 2026-12-06; parity amendment of 2026-12-07 (section 2b).

Reviewer: an independent reviewer (separate from the author of the bundle) who
did not write the author drafts of the bundle. It re-verified the bundle against the user-service tree at `543dac3` and, after main was merged, at `7b81574`,
the org bundle `specs/issue-307-k8s-native-platform/` (migration strategy, PRD, architecture, epics, org
readiness report), the php-backend-sdlc plugin planning contract (`commands/sdlc-plan.md`) and the
repository skill `bmad-autonomous-planning`. This closes condition C1. The same reviewer then applied the
fixes for its findings to the five other artifacts and rewrote this report from the author's draft, as
`run-summary.md` section 2a records; independence therefore covers the findings and the verdict on the drafts,
not the later fixes, which an automated review round re-checked (`run-summary.md` section 6). That round
changed the counts this report cites (messenger transports, test files) and nothing in the verdict.

## 1. Verdict

**READY WITH CONDITIONS** (plugin readiness verdict: **PASS**). The one blocking finding and all six major
findings are fixed in the bundle files; one major finding (IR-U02) left a product decision, OQ-7, which the owner has since decided (no cascade); C4 is closed. Conditions C2, C3 and C5 below stay open with named owners and do not block the
start of implementation (S21.1 in P0, S33.1 in P3).

| Condition                                                                                                                                                                                                                                                                                                  | Owner                      | State                                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- | ---------------------------------------- |
| C1 Independent review by a reviewer who did not write the author drafts, with blocking findings fixed                                                                                                                                                                                                      | independent reviewer       | **closed** by this review                |
| C2 Maintainers confirm the repo readings F1 (guard form), F2 (empty-value rule), F12 (no ULID type) and the dependency additions so the org `epics.md` can be fixed                                                                                                                                        | maintainers                | open; list in section 6                  |
| C3 Maintainer approves the protected-config steps (`deptrac.yaml` layers, removal of `Aws` and the narrow `AsyncAws` layer (OQ-8 open pending org confirmation), ECR publish retirement) when their stories start                                                                                          | maintainers                | open, later (S14.4 onwards)              |
| C4 (bundle; not the org C4 on `-rw`) OQ-7: no cascade for tokens of a removed OAuth client                                                                                                                                                                                                                 | owner                      | **closed**, decided 2026-12-06, option A |
| C5 OQ-8 answered in the plan by a reading that needs org confirmation: the reading that the v1.3 row "keep the AWS SDK out" excludes `aws/aws-sdk-php`: the avatar store (F15) moves to `async-aws/s3`, an S3-protocol client with no AWS IAM credentials that authenticates to R2 with an R2 S3 API token | maintainers                | open, pending org confirmation           |
| C6 Independent review of the parity amendment (section 2b), and owner answers to OQ-9 (SLO target, before S14.15) and OQ-10 (promotion reviewer set, before the first prod promotion); the S36.44 signed record is the owner's                                                                             | the maintainers and owners | **open**; none done yet                  |

## 2. What was verified against the code

- **Claim:** F1 no version column; compare-and-swap is a guarded conditional write
  - Evidence at `7b81574` (line numbers re-checked): no `version` in `config/doctrine/**`; `markAsRotatedIfActive`, `markGraceUsedIfEligible`, `markAsUsedIfUnused` are `updateOne()` with guard predicates, `consumeIfActive` is a guarded `remove()`; callers at `RefreshTokenCommandHandler` lines 197 and 260
  - Result: confirmed; nuance IR-U05, IR-U11
- **Claim:** F2 partial unique index is a non-empty filter, not soft delete
  - Evidence at `7b81574` (line numbers re-checked): `User.mongodb.xml`: unique `normalizedEmail` with `exists true` and `gt ''`; no `deletedAt` or soft-delete anywhere in `src/` or `config/`
  - Result: confirmed
- **Claim:** F3 `/healthz` allow-listed but unrouted
  - Evidence at `7b81574` (line numbers re-checked): `config/packages/security.yaml` line 20 and `config/services.yaml` line 536 (`PublicAccessResolver` pattern); no controller, route, API Platform resource or Caddy handler serves it; `/api/health` is `config/api_platform/resources/HealthCheck.yaml`
  - Result: confirmed
- **Claim:** F4 no ORM paginator
  - Evidence at `7b81574` (line numbers re-checked): `api_platform.doctrine: false`; the only paginator is `ArrayPaginator` in `UserCollectionProvider`
  - Result: confirmed
- **Claim:** F6 `ClientManager::remove` orphans tokens
  - Evidence at `7b81574` (line numbers re-checked): `remove()` then `flush()`; `reference-one ... store-as="id"` with no cascade in any mapping
  - Result: confirmed; consequence IR-U02
- **Claim:** F10 ODM recovers with `detach`/`clear`
  - Evidence at `7b81574` (line numbers re-checked): `detach` at `MongoDBUserRepository` line 57, `clear()` in its batch path, `clear(Class)` in five repositories, `refresh()` in `AuthorizationCodeManager`
  - Result: confirmed
- **Claim:** Runtime facts (PHP 8.4, Symfony 7.4, FrankenPHP 1.4, ODM 2.10, ORM 3.3, DBAL 4.4.3, no pdo_pgsql)
  - Evidence at `7b81574` (line numbers re-checked): `composer.json`, `composer.lock`, `Dockerfile`
  - Result: confirmed
- **Claim:** Counts at `7b81574`: 16 mapping files (15 documents and the superclass), 25 workflow files, 773 unit, 57 integration, 36 feature files
  - Evidence at `7b81574` (line numbers re-checked): file counts
  - Result: confirmed
- **Claim:** ODM-touching source files
  - Evidence at `7b81574` (line numbers re-checked): `grep -rlin 'mongo\|DocumentManager\|ODM' src` gives 36 at `7b81574` (27 at `f3ceda7`, 23 in the author draft)
  - Result: corrected (IR-U09)
- **Claim:** Messaging, supervisord, SQS client wiring, EMF wiring line numbers
  - Evidence at `7b81574` (line numbers re-checked): `messenger.yaml` (7 transports: 4 primary and 3 failure; `send-email` and `domain-events` retry 3 times from 60 s, `notification-events` 8 times from 1 s), `supervisord.conf` (2 programs, 10 procs each), `services.yaml` lines 348 to 373 (EMF), 398 to 439 (repository aliases), 635 and 790 to 809 (`SqsClient`)
  - Result: confirmed
- **Claim:** Profile facts (F11)
  - Evidence at `7b81574` (line numbers re-checked): `.claude/php-sdlc.yml` lines 13, 14, 77
  - Result: confirmed
- **Claim:** Org inheritance: 35 stories, ids, titles, sizes, dependencies
  - Evidence on this bundle at the head of the pull request (amended 2026-12-07; the code facts of section 2a stay at `7b81574`): script over both `epics.md` files
  - Result: 35 of 35 (30 original plus S14.14 to S14.18); sizes equal except the amended overage; repo-level extra edges: S33.4 before S33.6, S14.4 before S14.3, S33.3 before S14.2, S33.4 before S14.3, S14.7 before S33.7 and S33.12, and the edges of section 6
- **Claim:** Dependencies acyclic
  - Evidence on this bundle at the head of the pull request (amended 2026-12-07; the code facts of section 2a stay at `7b81574`): DFS over org plus repo-level edges
  - Result: acyclic
- **Claim:** Every story has Given/When/Then AC
  - Evidence on this bundle at the head of the pull request (amended 2026-12-07; the code facts of section 2a stay at `7b81574`): 35 `AC:` blocks, each with Given, When and Then
  - Result: pass
- **Claim:** Every US-FR covered by a story; every US-FR and US-NFR mapped to an org FR or NFR
  - Evidence at `7b81574` (line numbers re-checked): script over `prd.md` and `epics.md`
  - Result: pass after IR-U15
- **Claim:** Waves equal the org P3 and P0 tables for user-service
  - Evidence at `7b81574` (line numbers re-checked): org `epics.md` P0 and P3 wave tables
  - Result: pass; effective shifts recorded (IR-U03; S33.6 moves to wave 5 behind S33.4)
- **Claim:** No contradiction of the org strategy
  - Evidence at `7b81574` (line numbers re-checked): PostgreSQL 19 on CNPG, Pooler in transaction mode for PHP, Kafka (compose KRaft broker) instead of SQS, `vilna-service` chart, Argo Rollouts canary, cosign and GHCR digest, `deploy/prod` promotion, OpenFeature with GO Feature Flag (OFREP default), VictoriaMetrics
  - Result: consistent

## 2a. Rebaseline at `7b81574` (main merged)

After the independent review, main was merged into the branch (`7b81574`). Every inventory below was
re-verified against that tree by command (research section 6 and the matching sections), and the new surface
is planned in the bundle; the verdict and the findings of section 3 are unchanged.

| Fact                                                               | At `f3ceda7`                                                                   | At `7b81574`                                                                                                           | Planned in                   |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| Documents and mapping files (`find config/doctrine -name '*.xml'`) | 11 and 1 superclass (12 files)                                                 | 15 and 1 superclass (16 files)                                                                                         | S33.2, T33.3.3               |
| `MongoDB*Repository` classes                                       | 7 (11 `MongoDB*` unit tests)                                                   | 11 (15 unit tests)                                                                                                     | T33.4.9, T33.4.5             |
| `User` fields                                                      | none new                                                                       | `hasPassword`, `pendingEmail`, `avatarKey`                                                                             | T33.3.3, B34                 |
| Messenger transports                                               | 5 (3 primary, 2 failure)                                                       | 7 (4 primary, 3 failure); new `notification-events` pair relays to the topic `notifications`                           | T14.3.2, T14.3.8, `US-ADR-9` |
| `Aws\Sqs\SqsClient` wiring in `config/services.yaml`               | lines 406, 557 to 576                                                          | lines 635, 790 to 809                                                                                                  | T14.5.2                      |
| Source files touching ODM or Mongo                                 | 27                                                                             | 36                                                                                                                     | research section 6           |
| Test files touching ODM or MongoDB                                 | 73                                                                             | 102                                                                                                                    | S33.1, S33.4, S33.10         |
| New TTL index and atomic guards                                    | none                                                                           | `passkey_challenges.expires_at` TTL; passkey claim, passkey record update, e-mail change consume, supersede, tombstone | T33.7.4, T33.8.6, B27 to B33 |
| ODM-bound classes the first inventory missed                       | none                                                                           | `CachedUserRepository`, `AvatarUrlHydrationListener`, the passkey readiness command, two more backfill commands        | T33.4.10, T33.3.9, T33.10.3  |
| `aws/aws-sdk-php` after SQS and SES                                | removable                                                                      | still used by the S3 avatar client until T14.5.1 ports it to `async-aws/s3` (OQ-8 open pending org confirmation)       | OQ-8, C5, T14.5.1            |
| Bundle counts                                                      | 30 stories, 166 tasks, 34 US-FR, 14 US-NFR, B1 to B26, F1 to F14, OQ-1 to OQ-7 | 30 stories, 175 tasks, 34 US-FR, 14 US-NFR, B1 to B34, F1 to F17, OQ-1 to OQ-8                                         | all                          |

Not re-verified line by line in this rebaseline: research sections 4 (probes, keys, CORS) and 8; they were
spot-checked for the facts named in section 2 (`/healthz`, `api_platform.doctrine`, `ArrayPaginator`, Redis image,
committed `.env` secrets) and still hold.

## 2b. Parity amendment of 2026-12-07

The amendment adds stories S14.14 to S14.18, tasks, FR/NFR/ADR/risk/open-question ids and a parity trace so
that the Kubernetes platform gives user-service the same or better capability than the legacy AWS stack. It
changes the bundle from 30 stories and 175 tasks to 35 stories and 213 tasks. New ids: US-FR-35 to US-FR-45,
US-NFR-15 to US-NFR-18, US-ADR-16 to US-ADR-19, US-R8 to US-R12, OQ-9 to OQ-12, findings F18 to F20 and
assumptions A4 and A5.

**Independent review.** The readiness check below was run by the author of the amendment and is a
self-check. A first independent review returned BLOCK with two blocking findings, B1 (OQ-7 default, now option A,
no cascade) and B2 (migration Job always uses the CNPG `-rw` service, org decision C4), plus non-blocking
corrections; all are now fixed in the bundle. The fixes still need a second independent review (condition C6).

Readiness check re-run on the amended bundle:

| Check                                                             | Result                                                                                                                                                                                   |
| ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Story count, header and body                                      | 35 stories, 35 acceptance blocks                                                                                                                                                         |
| Unique task ids                                                   | 213, and every task reference in a story, the trace or the checklist resolves                                                                                                            |
| US-FR, US-NFR, US-ADR, finding and open-question ranges           | 45, 18, 19, F1 to F20, OQ-1 to OQ-12; no gap and no duplicate                                                                                                                            |
| Parity trace (`epics.md` section 7)                               | 42 of 42 audit rows mapped to a story, a task or an accepted residual                                                                                                                    |
| Counts across brief, PRD, epics, this report and run summary      | consistent                                                                                                                                                                               |
| Contradictions with decisions P-D1 to P-D10 and the org decisions | two found by the independent review (B1: OQ-7 default said cascade, org decided no cascade; B2: migration Job endpoint was conditional, org C4 says `-rw`); both fixed, none other known |
| Names of tools or vendors that the plan must not use, secrets     | none found by search                                                                                                                                                                     |
| Test gate                                                         | three layers and the subset rule are in `epics.md` section 3; no legacy test is weakened                                                                                                 |

Self-check findings of the amendment:

| ID   | Finding                                                                                                                                                                                                                                                                                      | State                            |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- |
| PA-1 | The repo sizes exceed the org sizes by about 8 days in total (section 5)                                                                                                                                                                                                                     | open, reported to the org        |
| PA-2 | Org S36.1 does not require `git diff --exit-code` or a credential-free gate; `ci-release` carries both                                                                                                                                                                                       | open, org change in section 6    |
| PA-3 | A deployed smoke needs an HTTP-only suite because the Behat contexts use the in-process kernel and the database (F18); the full Behat suite stays binding                                                                                                                                    | handled by T14.14.1 and T14.14.9 |
| PA-4 | The prod smoke is read-only (org S36.4), so authenticated prod flows are an accepted residual                                                                                                                                                                                                | accepted residual                |
| PA-5 | A second image for the smoke runner needs the shared workflow to publish it (A4)                                                                                                                                                                                                             | assumption, org confirmation     |
| PA-6 | Where the signed S36.44 record lives and whether `flags-lint` is a platform or repo script (A5)                                                                                                                                                                                              | assumption, owner decision       |
| PA-7 | OQ-7 default said cascade; org decided option A, no cascade (independent review B1)                                                                                                                                                                                                          | closed, bundle fixed             |
| PA-8 | S33.6 reaches wave 5 in this bundle and wave 4 in the org table                                                                                                                                                                                                                              | open, reported to the org        |
| PA-9 | Hosting target of org plan 1.3 (Contabo k3s, Cloudflare Tunnel, R2 backups, SES only on AWS) replaces the EC2, EBS and S3 assumptions; the avatar store endpoint on R2 is served by `async-aws/s3` (OQ-8 open pending the org's confirmation of the "no AWS SDK" reading, which is reported) | handled in round 26              |

## 3. Findings of the independent review

- **ID:** IR-U01
  - Severity: BLOCKING
  - Finding: S33.11 put `mongodb/mongodb` in an "isolated Composer group" (Composer has none) and a `MongoDB\` reader in `src/`, while S33.10 gates fail on any `mongodb/*` in `composer.json` and any `MongoDB\` in `src/`; S33.10's AC could not be met while the A1-false tooling exists
  - Status: **fixed**: `US-ADR-14`, T33.11.1, the S33.11 sequencing note, T33.10.1 and T33.10.7 now use `require-dev`, a `legacy_migration` image stage, a `legacy` Symfony environment and the exact-path legacy-tool allow-list LT-1 to LT-9 of `US-ADR-14`
- **ID:** IR-U02
  - Severity: MAJOR
  - Finding: `US-ADR-2` prejudged B19 ("after `ClientManager::remove` a token no longer validates") although S33.1 must pass on ODM and S33.5 must preserve every pinned outcome; if orphan tokens validate today, `ON DELETE CASCADE` is an unacknowledged behaviour change against US-NFR-2
  - Status: **fixed** in the bundle (`US-ADR-2` made conditional, F14, OQ-7, B19); decision **closed**: the owner decided OQ-7 on 2026-12-06, option A, no cascade (C4 closed; B19 stays the guard)
- **ID:** IR-U03
  - Severity: MAJOR
  - Finding: S14.3 writes the outbox row in the aggregate's PostgreSQL transaction, but aggregates reach PostgreSQL only in S33.4, and the org places both in wave 4 without an edge
  - Status: **fixed**: S14.3 header and the architecture dependency map add S33.4 as a repo-level dependency; S14.3 slides to wave 5, S14.5 to 6, no critical-path effect; org change listed (section 6)
- **ID:** IR-U04
  - Severity: MAJOR
  - Finding: S33.7 (CronJob template) and S33.12 (import Job template) edit `deploy/chart/` which only S14.7 creates; undeclared dependency
  - Status: **fixed**: repo-level edge S14.7 before the chart parts; the S33.7 command may merge first
- **ID:** IR-U05
  - Severity: MAJOR
  - Finding: `US-ADR-3` said the identity map is cleared after every guarded write "exactly as the ODM code does"; the code clears only after the bulk writes, syncs the managed `RecoveryCode` after `markAsUsedIfUnused`, and leaves the other guards untouched
  - Status: **fixed**: research 3.5, `US-ADR-3`, new matrix row B25, T33.1.3 and T33.8.2 references
- **ID:** IR-U06
  - Severity: MAJOR
  - Finding: behaviour matrix incomplete: multi-row reads without a sort (`AuthSession`/`RecoveryCode` `findByUserId`, refresh tokens by session, `ClientManager::list`, `findByEmails`) rely on MongoDB natural order, which PostgreSQL does not guarantee; `saveBatch` missing from B11
  - Status: **fixed**: B26 added, B11 extended, T33.1.4 and T33.4.2 references
- **ID:** IR-U07
  - Severity: MAJOR
  - Finding: estimate reconciliation (43 days against 3 to 4 weeks) did not record that the org readiness report already accepted the gap as IR-17 with the S21.6 and S0.7 condition
  - Status: **fixed**: reconciliation row in `epics.md` section 5; see section 5 below
- **ID:** IR-U08
  - Severity: MINOR
  - Finding: "critical path 31 matches the org 31"; the org P3 critical path is 32 because it ends with S0.11
  - Status: **fixed** (`epics.md` section 4)
- **ID:** IR-U09
  - Severity: MINOR
  - Finding: ODM-touching source files are 27, not 23; the list omitted `MongoDBWriteResultCounter.php`
  - Status: **fixed** (research 3.6 and 6)
- **ID:** IR-U10
  - Severity: MINOR
  - Finding: RF-5 claimed no new directory; the plan creates `migrations/`, `deploy/`, `contracts/` and several test directories (none is a class-type directory under `src/`)
  - Status: **fixed**: convention in `epics.md`; acknowledgement per first-creating PR
- **ID:** IR-U11
  - Severity: MINOR
  - Finding: guard result described as the match count; `MongoDBWriteResultCounter` returns modified or deleted counts (equal for these guards)
  - Status: **fixed** (research 3.5)
- **ID:** IR-U12
  - Severity: MINOR
  - Finding: wrong file lists: T33.1.9 (Behat files), T33.4.5 ("12 MongoDB\*Test" is 11 files plus `CachedUserRepositoryTestCase`), T33.8.3 (a `MongoDBWriteResultCounterTest` that does not exist)
  - Status: **fixed**
- **ID:** IR-U13
  - Severity: MINOR
  - Finding: org S21.3 AC names "a ULID and a UUID custom type"; user-service has no ULID type
  - Status: **fixed** in the bundle (F12, S21.3 AC note); org change listed
- **ID:** IR-U14
  - Severity: MINOR
  - Finding: org S14.6 traces FR-58 and FR-75 but implements FR-52; the org FR-52 traceability row omits S14.6
  - Status: **accepted** in the bundle (PRD maps US-FR-10 to FR-52); org change listed
- **ID:** IR-U15
  - Severity: MINOR
  - Finding: PRD mapping: US-NFR-1 cited NFR-28 (pin file and layouts) instead of NFR-29 only; US-NFR-2 cited only risk R4; NFR-28 had no repo requirement; seven secondary FR references missing from story headers
  - Status: **fixed** (`prd.md`, story headers marked "contributes to")
- **ID:** IR-U16
  - Severity: MINOR
  - Finding: T14.4.1 said half-day spike, research and readiness one day
  - Status: **fixed** (one day)
- **ID:** IR-U17
  - Severity: MINOR
  - Finding: plugin contract shape: `sdlc-plan` names `brief.md`, `epics-stories.md`, `readiness.md`, a PASS/FAIL verdict, independent/dependent stories and `> Assumption:` lines; the repo skill requires a Subagent Execution Log and validation rounds in `run-summary.md`
  - Status: **fixed** for verdict, independence rule (`epics.md` section 4) and run summary; **accepted** for file names and assumption form (repository rules win over the plugin per the governance block; defaults are OQ-1 to OQ-8)
- **ID:** IR-U18
  - Severity: MINOR
  - Finding: the previous coverage table attributed FR-53 to S14.12 (not an org trace) and omitted S14.6 under FR-75
  - Status: **fixed** (section 4)
- **ID:** IR-U19
  - Severity: MINOR
  - Finding: brief R39 said 82 days sit on the P3 critical path and counted an early start
  - Status: **fixed** (31 days; early start not counted, as org R39)
- **ID:** IR-U20
  - Severity: MINOR
  - Finding: architecture diagram showed three worker Deployments; `US-ADR-13` has four (outbox relay)
  - Status: **fixed**

Totals: 1 BLOCKING (fixed), 6 MAJOR (6 fixed in the bundle; the IR-U02 decision is closed as C4),
13 MINOR (11 fixed, 2 accepted). Author findings RF-1 to RF-8 were re-checked and stand; RF-5 is
superseded by IR-U10.

## 4. Requirement to story coverage

| Org requirement | Repo requirements                                          | Stories                                                                        |
| --------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------ |
| FR-52           | US-FR-10, US-FR-34                                         | S14.6, S28.2                                                                   |
| FR-53           | US-FR-16 (refines; org traces S14.12 to FR-75)             | S14.12                                                                         |
| FR-54           | US-FR-7, US-FR-9                                           | S14.4, S14.5                                                                   |
| FR-58           | US-FR-1 to US-FR-14, US-FR-35, US-FR-41                    | S14.1 to S14.10, S14.13, S14.17, S21.1, S28.2, S33.10                          |
| FR-65           | US-FR-22 to US-FR-26, US-FR-30 to US-FR-33                 | S33.5 to S33.9, S21.1, S21.2, S21.3, S21.5                                     |
| FR-66           | US-FR-13, US-FR-18 to US-FR-27, US-NFR-2                   | S14.9, S21.1, S33.1 to S33.10                                                  |
| FR-73           | US-FR-4, US-FR-14, US-FR-15, US-FR-28, US-FR-29, US-NFR-12 | S14.1, S14.10, S14.11, S33.11, S33.12                                          |
| FR-75           | US-FR-16, US-FR-17                                         | S14.6, S14.12, S14.13                                                          |
| NFR-21          | US-FR-17, US-NFR-9                                         | S14.13                                                                         |
| NFR-28          | US-FR-11                                                   | S14.7, S14.13                                                                  |
| FR-81           | US-FR-35, US-FR-36, US-FR-37, US-NFR-15                    | S14.7, S14.14, S14.9                                                           |
| FR-84           | US-FR-42                                                   | S14.18                                                                         |
| FR-85           | US-FR-39, US-NFR-18                                        | S14.15, S14.4                                                                  |
| FR-86           | US-FR-45                                                   | S14.7                                                                          |
| FR-88           | US-FR-38, US-FR-45                                         | S14.7                                                                          |
| FR-89           | US-FR-43                                                   | S14.10                                                                         |
| FR-90           | US-FR-44                                                   | S14.13, S14.12                                                                 |
| FR-92           | US-FR-36, US-FR-39, US-FR-40, US-FR-41, US-FR-42           | S14.14, S14.15, S14.4, S14.16, S14.17, S14.3, S14.18                           |
| NFR-33          | US-FR-37, US-FR-44, US-NFR-15, US-NFR-16                   | S14.14, S14.9, S14.13, S14.12 (US-NFR-16: trace table of `epics.md` section 7) |
| NFR-34          | US-NFR-17                                                  | S14.18                                                                         |

| Repo NFR                                                       | Where it is verified                                                         |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| US-NFR-1 gates not lowered                                     | definition of done of every story; S33.10, S14.9 full `make ci`              |
| US-NFR-2 behaviour parity                                      | S33.1 matrix B1 to B34, S33.5, openapi-diff, GraphQL inspector, Schemathesis |
| US-NFR-3 zero downtime                                         | S14.8 (PreSync, expand-only lint), S14.13                                    |
| US-NFR-4 data isolation                                        | S21.5 T21.5.5, S14.13 egress                                                 |
| US-NFR-5 supply chain                                          | S14.7 workflows, S14.1 image test and Trivy, S14.3 multi-arch build          |
| US-NFR-6 secrets                                               | S14.1 T14.1.5, S14.10                                                        |
| US-NFR-7 hardening                                             | S14.1, S14.7 admission fixtures, S14.13 egress                               |
| US-NFR-8 observability                                         | S14.4                                                                        |
| US-NFR-9 performance and capacity                              | S14.13, `make memory-tests` in S33.4 and S33.10                              |
| US-NFR-10 portability                                          | S14.5 `no-aws-check`                                                         |
| US-NFR-11 security non-regression                              | S33.1 pinning, S14.3 event schema PII test                                   |
| US-NFR-12 reversibility                                        | S33.12, S14.11                                                               |
| US-NFR-13 shard-ready (OAuth token tables: recorded exception) | S33.2 T33.2.4                                                                |
| US-NFR-14 governance                                           | conventions in `epics.md`, protected tasks marked                            |
| US-NFR-15 to US-NFR-18 parity                                  | `epics.md` section 7 trace, S14.14 to S14.18, test-gate map in section 3     |

## 5. Effort reconciliation with the org plan

The strategy (5.4, section 8 and FR-65) sizes E33 at 3 to 4 engineer-weeks (15 to 20 days); the org
`epics.md` and this bundle plan 43 engineer-days (S33.1 to S33.10: 35 days; S33.11 and S33.12, the A1-false
tooling and rehearsal: 8 days). The org readiness report already records this gap as IR-17 (MAJOR, accepted
with condition: S21.6 reconciles the story sizes with the confirmed estimate and S0.7 tells the product
owner at the P0 exit). This review confirms the bottom-up view supports 43, not 15 to 20: the test rewrite
alone touches 102 files under 100 percent line coverage and MSI 100. Recorded reconciliation: 43 days
is the planning number; 3 to 4 weeks remains the strategy figure until S21.6; no scope is added or dropped
here. Schedule effect: the user-service part of the P3 critical path is 31 days (org 32 including S0.11),
inside the 7 to 9 week phase; the repo-level edges add no critical-path days.

Parity amendment: E14 grows from 39 to 51 days (org: 18 stories and 51 days) and the user-service total
is 107 days. The org sizes S14.14 to S14.18 at 3, 3, 1, 3 and 2 days. The repo plan sizes the same work about
8 days larger in total (S14.2 +1, S14.3 +0.5, S14.7 +1, S14.10 +0.5, S14.13 +0.5, S14.14 +2, S14.15 +1, S14.16 +1,
S14.18 +0.5) because the audit sized the fixes larger. The overage is shown in `epics.md` section 5 as a
separate "Parity amendment" row and is not agreed with the org. The critical path stays at 31 days; a second
chain (S33.4, S14.3, S14.17, S14.12, S14.13) ties with it, so the overage can move the path if it lands on
that chain.

## 6. Findings the org epics must change (for bootstrap-infrastructure#311, condition C2)

| Org story or item                         | Change                                                                                                                                                                          | Source           |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- |
| S33.8 (title, story, both AC), S21.3 AC 1 | "`UPDATE ... WHERE version = ?`" becomes "`UPDATE ... WHERE <guard predicate>`, zero affected rows is the conflict"; also strategy step 7, E33 row, R4, FR-65 and FR-66 wording | F1               |
| S33.6 AC 2, S21.2 AC 1                    | replace the soft-delete scenario ("non-deleted rows", "a soft-deleted user") with the empty-value rule                                                                          | F2               |
| S21.3 AC 2                                | "a ULID and a UUID custom type" becomes "the UUID type and a list type (scopes)"                                                                                                | F12, IR-U13      |
| S21.5 (and FR-65)                         | the API Platform ORM paginator case is not applicable to user-service (`doctrine: false`, `ArrayPaginator`)                                                                     | F4               |
| S14.7, S14.13                             | S14.7 adds `ci.yml`, `publish.yml`, `promote.yml`; the retirement of `publish-poc-images.yml` and the POC publisher is a task (S14.13)                                          | F7, RF-6         |
| S14.2                                     | add dependency S33.3                                                                                                                                                            | RF-1             |
| S14.3                                     | add dependency S33.4                                                                                                                                                            | F13, IR-U03      |
| S33.6                                     | add dependency S33.4 (T33.6.2 and T33.6.3 extend `DoctrineUserRepository` of T33.4.1)                                                                                           | round 2, item 5  |
| S14.3                                     | add dependency S14.4 (T14.4.6 must move `BrokerCheckSubscriber` off SQS before LocalStack is deleted)                                                                           | round 4, item 10 |
| S33.7, S33.12                             | add dependency S14.7 (chart templates)                                                                                                                                          | IR-U04           |
| S14.6 and the FR-52 traceability row      | add trace FR-52                                                                                                                                                                 | IR-U14           |

Parity amendment additions:

| Org story or item                                                   | Change                                                                                                             | Source       |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------ |
| S36.1                                                               | add `git diff --exit-code` after the gate and require that the gate needs no credentials (carried by `ci-release`) | US-FR-35     |
| S14.7                                                               | add dependencies S36.1, S36.41, S36.28, S36.32 and trace FR-81, FR-88                                              | US-FR-36, 42 |
| S14.10                                                              | add dependency S36.36 and trace FR-89                                                                              | US-FR-44     |
| S14.2, S14.3, S14.7, S14.10, S14.13, S14.14, S14.15, S14.16, S14.18 | confirm or correct the sizes; the repo plan is about 8 days larger in total                                        | section 5    |
| Shared publish workflow                                             | confirm that a second image (`smoke_runner`) can be published (A4)                                                 | A4           |
| S36.44                                                              | name the location of the signed record and say whether `flags-lint` is a platform or a repo script (A5)            | A5           |
| S33.6                                                               | wave 5 in this bundle, wave 4 in the org table                                                                     | PA-8         |

No org change is needed for F3, F6, F10 or the estimate (IR-17 already covers it).

## 7. Open risks carried into implementation

| ID              | Risk                                                                                                                                                                                | Owner story      |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- |
| R4, US-R2       | the pinning suite is only as good as its matrix (appendix A, B1 to B34); B19 and B23 are observed first                                                                             | S33.1            |
| US-R1           | worker-mode manager lifecycle                                                                                                                                                       | S33.4            |
| US-R3           | Pooler and migrator behaviour unknown until S21.5                                                                                                                                   | S21.5            |
| US-R4           | outbox latency on registration                                                                                                                                                      | S14.3, S14.13    |
| R39             | schedule: 43 days of E33 against 3 to 4 weeks, accepted as org IR-17, reconciled by S21.6; E14 is 51 days                                                                           | S21.6            |
| US-R8 to US-R12 | parity risks (deployed smoke, gate lanes, signed record, DLQ retention, alert tests), see `architecture.md`                                                                         | S14.14 to S14.18 |
| OQ-1 to OQ-12   | recorded in `product-brief.md`, each with a default; OQ-7 is decided (no cascade), OQ-8 open pending org confirmation (`async-aws/s3` meanwhile), OQ-9 and OQ-10 by the owners (C6) | named stories    |

## 8. Author findings fixed during authoring (re-checked by this review)

| ID   | Finding                                                                   | Fix                                                                                        |
| ---- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| RF-1 | S14.2 needs the PostgreSQL idempotency table but the org lists only S13.3 | repo-level extra dependency S33.3                                                          |
| RF-2 | Behat contexts used ODM directly                                          | T33.1.9 (file list corrected by IR-U12)                                                    |
| RF-3 | hybrid state between S33.4 and S33.5                                      | transitional topology in `epics.md` section 2                                              |
| RF-4 | new vendor namespaces uncovered for `deptrac --fail-on-uncovered`         | T14.4.8, T14.6.4, T14.5.5, T33.11.1 (`MongoDB` layer, removed by T14.11.4) **[protected]** |
| RF-5 | new class-type directories need approval                                  | no new class-type directory under `src/`; other new directories listed (IR-U10)            |
| RF-6 | org S14.7 omits the workflows and the ECR retirement                      | T14.7.6 and T14.13.4                                                                       |
| RF-7 | non-root cannot bind 80                                                   | listener 8080, management 9090                                                             |
| RF-8 | S33.6 soft-delete AC does not apply                                       | empty-value rule (F2)                                                                      |

## 9. Recommendation

The verdict of section 1 stands for the original bundle. The parity amendment has had a self-check only; it
needs an independent review (C6) before it is called ready. Proceed with the planning-only PR. Implementation order is the wave plan in `epics.md` section 4 with the
effective shifts noted there, one pull request at a time, starting with S21.1 in P0 and S33.1 in P3. File the section 6 list against bootstrap-infrastructure#311 (C2).
