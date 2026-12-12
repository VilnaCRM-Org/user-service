# Run summary: user-service E14 and E33 bundle

Bundle: `specs/573-k8s-migration-e14-e33/` · Branch: the working branch · Date: 2026-12-06 · Inventory baseline: 7b81574 (main merged) ·
Plugin: php-backend-sdlc · Scope: planning only, no production code, protected config or steering file touched.

## 1. Objective

Produce the repository-scoped BMAD bundle for E14 "Run user-service on Kubernetes" (#573) and E33 "Move
user-service from Doctrine ODM to Doctrine ORM on PostgreSQL" (#572), plus the user-service slices of E21 (S21.1,
S21.2, S21.3, S21.5) and E28 (S28.2). Org story ids are inherited and expanded into repository tasks.
Org documents are referenced as `specs/issue-307-k8s-native-platform/<file>` in VilnaCRM-Org/bootstrap-infrastructure#311.

## 2. Stages

| Stage                    | Artifact                      | Notes                                                                                   |
| ------------------------ | ----------------------------- | --------------------------------------------------------------------------------------- |
| Research                 | `research.md`                 | ODM inventory, findings F1 to F20                                                       |
| Product brief            | `product-brief.md`            | scope, risks, open questions OQ-1 to OQ-12                                              |
| PRD                      | `prd.md`                      | 45 US-FR, 18 US-NFR, traceability to org FR/NFR                                         |
| Architecture             | `architecture.md`             | schema, US-ADR-1 to US-ADR-19, wave plan, risks                                         |
| Epics and stories        | `epics.md`                    | 35 stories, 213 tasks, behaviour matrix B1 to B34, parity trace of 42 rows              |
| Implementation readiness | `implementation-readiness.md` | READY WITH CONDITIONS (plugin PASS); C1 closed; parity amendment self-checked only (C6) |

All stage drafts were written by the author of the bundle, in one pass. The independent review was
then run by an independent reviewer who did not write the bundle (section 2a) and was not skipped. That reviewer produced the
findings and the verdict, and it also applied the fixes to the five other artifacts and rewrote
`implementation-readiness.md` from the author's draft; it did not write the original drafts. The automated review in section 6 was followed by the independent rebaseline and follow-up review in section 7.

### 2a. Subagent Execution Log

| Phase                    | BMALPH command             | Owner                                           | Artifact owned                                                                                       |
| ------------------------ | -------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Research                 | `analyst`                  | author of the bundle                            | `research.md`                                                                                        |
| Product brief            | `create-brief`             | author of the bundle                            | `product-brief.md`                                                                                   |
| PRD                      | `create-prd`               | author of the bundle                            | `prd.md`                                                                                             |
| Architecture             | `create-architecture`      | author of the bundle                            | `architecture.md`                                                                                    |
| Epics and stories        | `create-epics-stories`     | author of the bundle                            | `epics.md`                                                                                           |
| Implementation readiness | `implementation-readiness` | author of the bundle (self-check, draft)        | first draft of `implementation-readiness.md`                                                         |
| Independent review       | `implementation-readiness` | independent reviewer (did not write the bundle) | findings and verdict; final `implementation-readiness.md`; fixes applied to all five other artifacts |

### 2b. Validation rounds

| Artifact                      | Rounds | Notes                                                                                                  |
| ----------------------------- | ------ | ------------------------------------------------------------------------------------------------------ |
| `research.md`                 | 2      | author pass; independent review (IR-U05, IR-U09, IR-U11; findings F12 to F14 added)                    |
| `product-brief.md`            | 2      | author pass; independent review (IR-U19, OQ-7)                                                         |
| `prd.md`                      | 2      | author pass; independent review (IR-U15)                                                               |
| `architecture.md`             | 2      | author pass; independent review (IR-U01 to IR-U05, IR-U20)                                             |
| `epics.md`                    | 2      | author pass; independent review (IR-U01 to IR-U04, IR-U06 to IR-U08, IR-U10 to IR-U16)                 |
| `implementation-readiness.md` | 2      | author draft; rewritten by the independent reviewer, who also applied the fixes (20 findings, verdict) |

## 3. Skill triage

Repository skills (`.claude/skills`):

| Skill                                                 | Verdict        | Evidence or reason                                                                                                 |
| ----------------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------ |
| bmad-autonomous-planning                              | EXECUTE        | followed its bundle structure and naming; Subagent Execution Log and validation rounds added in the review         |
| code-organization                                     | EXECUTE        | new classes placed only in existing directories; non-class-type new directories listed for approval (IR-U10)       |
| documentation-sync                                    | EXECUTE        | doc impact listed per story (S14.9, S33.10); this change adds only specs                                           |
| quality-standards                                     | EXECUTE        | thresholds copied unchanged into every definition of done; protected tasks marked                                  |
| database-migrations                                   | EXECUTE        | source of the ODM inventory; the ORM migration tasks in S33.3 supersede it                                         |
| implementing-ddd-architecture                         | NOT APPLICABLE | no code written; layer rules applied to task placement only                                                        |
| deptrac-fixer                                         | NOT APPLICABLE | no code, Deptrac not run; layer changes requested from a maintainer (C3)                                           |
| complexity-management                                 | NOT APPLICABLE | no code written                                                                                                    |
| ci-workflow                                           | NOT APPLICABLE | docs-only change; `make ci` not run, listed in every code story                                                    |
| testing-workflow                                      | NOT APPLICABLE | no tests changed; test tasks planned in S33.1 and per story                                                        |
| api-platform-crud                                     | NOT APPLICABLE | no resource added; pagination (F4) recorded in research                                                            |
| openapi-development                                   | NOT APPLICABLE | no endpoint change; contract diffs planned in S33.1                                                                |
| cache-management                                      | NOT APPLICABLE | no cache change; Redis usage inventoried only                                                                      |
| observability-instrumentation                         | NOT APPLICABLE | no code; EMF to Prometheus mapping planned in S14.4 (skill is stale, finding F9)                                   |
| query-performance-analysis                            | NOT APPLICABLE | no queries run; index design is in S33.3 and S21.5                                                                 |
| structurizr-architecture-sync                         | NOT APPLICABLE | `workspace.dsl` not changed; update task planned in S33.10 and S14.9                                               |
| load-testing                                          | NOT APPLICABLE | no scenario changed; load and soak planned in S14.13                                                               |
| documentation-creation                                | NOT APPLICABLE | not a new project                                                                                                  |
| code-review                                           | NOT APPLICABLE | no PR review comments to handle                                                                                    |
| bmad-fr-nfr-review-gate                               | NOT APPLICABLE | gate is post-implementation; run it with `BMAD_REVIEW_SPEC_PATH=specs/573-k8s-migration-e14-e33` when stories land |
| clean-architecture-llm                                | NOT APPLICABLE | no LLM-backed module involved                                                                                      |
| README.md, AI-AGENT-GUIDE.md, SKILL-DECISION-GUIDE.md | EXECUTE        | read to choose skills and the verification list                                                                    |

Plugin skills:

| Skill               | Verdict        | Reason                                                                                                                        |
| ------------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| security-audit      | NOT APPLICABLE | no code to audit now; planned before S14.3 (event payload) and S14.10 (keys, secrets)                                         |
| other plugin skills | NOT APPLICABLE | the plugin command `sdlc-plan` was followed for the plan; the others (implement, review, qa, finish-pr) apply to code stories |

## 4. Commands run

| Command                                                                          | Result                                                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| story and FR coverage scripts over `prd.md`, `epics.md`                          | 35 of 35 org stories, 45 of 45 US-FR covered, 35 `AC:` blocks, 213 tasks (rerun 2026-12-08 on the amended bundle)                                                                                                                                                                                       |
| path existence check for every path named in the bundle                          | pass; only marked-new paths are missing                                                                                                                                                                                                                                                                 |
| `npx --yes prettier@3.8.4 --check specs/573-k8s-migration-e14-e33/`              | Prettier 3.8.4, the version printed by the log of the lint job of the repository's lint workflow (`.github/workflows/code-lint-and-prettify.yml`, line `[MARKDOWN_PRETTIER] prettier: 3.8.4`): all files formatted. With the `Makefile` pin 3.5.3 only two blank lines after lists in `epics.md` differ |
| count and consistency script over the amended bundle (rerun 2026-12-08, round 8) | 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, ADR 1 to 19, trace 42 of 42, no missing task reference                                                                                                                                                                                                      |
| `git diff --check`, `git status --short`                                         | clean; only `specs/573-k8s-migration-e14-e33/` added                                                                                                                                                                                                                                                    |
| `make ci`, `make ai-review-loop`, Deptrac, Psalm, tests                          | not run: docs-only change, containers not started                                                                                                                                                                                                                                                       |
| markdownlint-cli 0.49.0, default rules, MD013 at 400                             | 0 errors on the seven files; qlty not run: not installed in this environment                                                                                                                                                                                                                            |

## 5. Open items

C1 independent review: **done** (20 findings: 1 blocking, 6 major, 13 minor; all blocking and major fixed in
the bundle). Closed since: C4 (OQ-7, decided 2026-12-06, option A, no cascade). Still open: C2 maintainer confirmation of F1, F2, F12
and the dependency additions so the org
`epics.md` can be corrected (list in `implementation-readiness.md` section 6), C3 protected-config approvals
under `approved-config-change`, C5 OQ-8 (S3 client of the avatar store, F15) before S14.5, the Prometheus
storage choice for CLI consumers (S14.4 spike), and C6 (independent review of the parity amendment, owner answer to OQ-9 before S14.15 and to OQ-10 before the first
prod promotion). Recommended next step: open the planning-only PR, then start S21.1 in P0.

## 6. Review round (automated reviewer, 14 findings)

An automated reviewer raised 14 comments on the pull request at `f3ceda7`. Each was checked against the
repository (`config/packages/messenger.yaml`, `tests/`, `features/`, `src/`) and against the other artifacts;
all 14 were valid. This round was applied as documentation changes only. One task was added (T14.11.4), so the
bundle then had 166 tasks (175 after round 2).

- **#:** 1
  - Comment: 4815473493
  - Location: `architecture.md` US-ADR-9
  - Verdict: valid
  - What was done: A deterministic message id does not make SMTP idempotent. Defined the durable `mail_deliveries` record (unique `(event_id, subscriber)`, claim by `INSERT ... ON CONFLICT DO NOTHING`, stale-lease takeover by conditional `UPDATE`, mark or release with a lease-token check). SMTP is stated as at-least-once in the residual window; the stable `Message-ID` and the
    lease length mitigate it; accepted as residual risk R8 (architecture, brief). Aligned US-FR-5, T14.2.3, T14.2.6 and the S14.2 AC. No artifact claims exactly-once e-mail.
- **#:** 2
  - Comment: 4815473496
  - Location: `prd.md` US-FR-6
  - Verdict: valid
  - What was done: Relay is at-least-once. Acceptance now requires no lost event after a relay restart, duplicates carrying the same `event_id`, and consumer deduplication; `enable.idempotence=true` noted as duplicate reduction only. Aligned T14.3.3, T14.3.7, the S14.3 AC and ADR-9.
- **#:** 3
  - Comment: 4815473499
  - Location: `prd.md` US-FR-18
  - Verdict: valid
  - What was done: Replaced "pass unchanged" by "every pinned outcome preserved", with the single OQ-7 exception for the B19 client-removal expectations. Aligned US-FR-22, S33.5 (T33.5.7 and AC) and the readiness text of IR-U02.
- **#:** 4
  - Comment: 4815473517
  - Location: `product-brief.md` success list
  - Verdict: valid
  - What was done: Same wording in the brief's "Behaviour preserved" criterion.
- **#:** 5
  - Comment: 4815473500
  - Location: `research.md` section 6
  - Verdict: valid
  - What was done: Test inventory recounted: 73 files, not 60 (command and categories in research section 6, epics section 5, architecture US-R2, readiness section 5). T33.4.5 now names the 13 `CachedUserRepository*` files that mock `DocumentManager`.
- **#:** 6
  - Comment: 4815473502
  - Location: `research.md` section 2
  - Verdict: valid
  - What was done: `messenger.yaml` has 3 primary transports (`send-email`, `insert-user-batch`, `domain-events`) and 2 failure transports. Corrected research, T14.3.2 (five DSN env keys) and the readiness evidence row.
- **#:** 7
  - Comment: 4815473509
  - Location: `prd.md` US-FR-12
  - Verdict: valid
  - What was done: Added the outbox relay to the worker list (S14.8 and ADR-13 already had `worker-outbox`).
- **#:** 8
  - Comment: 4815473511
  - Location: `prd.md` US-FR-13
  - Verdict: valid
  - What was done: Scoped the MongoDB and LocalStack gates to production and runtime images, production Composer requirements and normal CI and compose paths; excepted the exact-path legacy-tool allow-list LT-1 to LT-9 (defined in US-ADR-14).
- **#:** 9
  - Comment: 4815473524
  - Location: `prd.md` US-FR-27
  - Verdict: valid
  - What was done: Same scope and allow-list for the removal; deletion point T14.11.4 (new) after the human-approved switch or tooling decommission. Aligned T33.10.7, the S33.10 AC, T14.9.3, T33.11.4, T33.11.5 and the S33.11 sequencing note.
- **#:** 10
  - Comment: 4815473519
  - Location: `product-brief.md` success list
  - Verdict: valid
  - What was done: "No AWS or MongoDB left" is scoped the same way and names the allow-list.
- **#:** 11
  - Comment: 4815473514
  - Location: `run-summary.md` section 2
  - Verdict: valid
  - What was done: Provenance reconciled: the independent reviewer produced the findings and verdict and applied the fixes to the five artifacts; it did not write the author drafts. `implementation-readiness.md` no longer says it wrote no part of the bundle.
- **#:** 12
  - Comment: 4815473515
  - Location: `run-summary.md` section 2
  - Verdict: valid
  - What was done: "B1 to B24" corrected to "B1 to B26" (epics appendix A); no other stale B range remained then (round 2 extends the matrix to B34).
- **#:** 13
  - Comment: 4815473527
  - Location: `run-summary.md` section 2
  - Verdict: valid
  - What was done: "F1 to F11" corrected to "F1 to F14" (research section 7); no other stale F range remained then (round 2 extends the findings to F17).
- **#:** 14
  - Comment: 4815473534
  - Location: `prd.md` US-NFR-13
  - Verdict: valid
  - What was done: Rephrased: tenant-scoped tables carry the user or organisation id as an indexed distribution-key column (composite key or co-located); primary keys stay entity ids; no customer-tenant key. Aligned US-FR-19, architecture section 3 and T33.2.4.

## 7. Review round 2 (rebaseline to `7b81574` and follow-ups)

An independent reviewer did not confirm round 1, and main had been merged into the branch (`7b81574`), so the
bundle no longer matched the tree. This round re-verified every inventory against `7b81574` by command and planned
the new surface; it did not defer the work. Counts after the round: 15 documents plus the superclass (16 mapping
files), 11 `MongoDB*Repository` classes, 15 document tables plus the outbox, idempotency and mail-delivery tables,
7 Messenger transports, 36 source files and 102 test files touching ODM or MongoDB, 30 stories, 175 tasks
(9 added), 34 US-FR, 14 US-NFR, B1 to B34, F1 to F17, OQ-1 to OQ-8.

- **Item:** A. Rebaseline
  - What was done: Research sections 2, 3.1, 3.3, 3.5, 3.6, 5 and 6 recounted (commands in research section 6 and `implementation-readiness.md` section 2a); the baseline is recorded in the research header and here. New documents `EmailChangeRequest`, `PasskeyChallenge`, `PasskeyCredential`, `UnlinkedSocialIdentity`, new `User` fields `hasPassword`, `pendingEmail`, `avatarKey`.
    Architecture section 3 has four new tables and three new `users` columns with keys and indexes (`user_id` leads every user index, US-NFR-13). PRD US-FR-6, 9, 18, 19, 21, 24, 25, 28 and US-NFR-7, 10 updated. US-ADR-3 gains the new guards, US-ADR-4 the backfills, US-ADR-5 the passkey challenge cleanup, US-ADR-9 maps `notification-events` and `failed-notification-events` onto
    the shared transport, the outbox and the existing topic `notifications` and drops the Redis relay. New tasks: T33.1.10 to T33.1.12, T33.3.9, T33.4.9, T33.4.10, T33.7.4, T33.8.6, T14.3.8; edited: T33.1.5, T33.1.9, T33.2.1, T33.3.3, T33.3.8, T33.4.2 to T33.4.6, T33.5.3, T33.7.2, T33.7.3, T33.8.4, T33.10.2, T33.10.3, T33.10.6, T33.11.1, T14.2.1, T14.3.2, T14.3.5, T14.5.1,
    T14.5.2, T14.5.6. Appendix A gains B27 to B34. New findings F15 (S3 avatar client keeps `aws/aws-sdk-php`, OQ-8, condition C5), F16 (notification relay), F17 (`CachedUserRepository` and `AvatarUrlHydrationListener` are ODM-bound, the first inventory was wrong). The passkey challenge TTL is replaced like S33.7; the new guards are planned like S33.8.
- **Item:** B. Brief US-R2
  - What was done: The stale 60-file rewrite count is now 102 files.
- **Item:** C. Mail claim transactions
  - What was done: US-ADR-9 step 1 and T14.2.3: claim, takeover, mark and release each commit in their own short transaction on a separate connection, never inside `doctrine_transaction`; a claim that inserts zero rows and finds no row is retried at once.
- **Item:** D. Lease versus retry budget
  - What was done: US-ADR-9 step 1 and T14.2.6: the retry schedule of every `mail_deliveries` subscriber (the `user.mail.v1` topic is retired, round 21f) is longer in total than the lease, asserted by a configuration test.
- **Item:** E. Where `ext-mongodb` lives
  - What was done: LT-5, T33.11.1, T33.10.1 and US-ADR-14 now say: dev/test and `legacy_migration` stages only, never `frankenphp_prod` or the worker stages (today the extension is installed in `frankenphp_base`, which every stage inherits); `mongodb/mongodb` in `require-dev` and `packages-dev` of the lock.
- **Item:** F. T14.11.4 timing
  - What was done: T14.11.4 is a follow-up that does not block closing S14.11; it runs after the production switch (after S14.13 and the ladder at 100 percent) or after the decommission when A1 is true. The S14.11 AC, US-ADR-14 deletion point, PRD and brief are aligned.
- **Item:** G. Readiness IR-U01
  - What was done: The status now names the exact-path allow-list LT-1 to LT-9 of `US-ADR-14`.
- **Item:** H. US-NFR-13
  - What was done: Rephrased: indexed (alone or as the leading column of a composite index) so rows can be co-located by it, primary keys stay entity ids.

### Reviewer corrections after the rebaseline (round 2, items 1 to 7)

The independent reviewer did not confirm the rebaselined bundle. Counts at that round, unchanged by it: 30 stories, 175 tasks,
34 US-FR, 14 US-NFR, B1 to B34, F1 to F17, OQ-1 to OQ-8. The bundle has no separate `README.md`; the counts live in
the six artifacts and this file, which were all checked.

- **Item:** 1. DBAL type twins
  - What was done: T33.3.2 adds five new DBAL classes beside the ODM ones (`DomainUuidDbalType` in `src/Shared/Infrastructure/DoctrineType/`; `OAuth2ScopeDbalType`, `OAuth2GrantDbalType`, `OAuth2RedirectUriDbalType`, `OAuthProviderDbalType` in `src/OAuth/Infrastructure/DoctrineType/`), registered in `doctrine.yaml` under the same type names, with unit tests; the ODM classes
    stay in `doctrine_mongodb.yaml` until S33.10. T33.5.1 is B18 on the ORM adapters through the twins; T33.10.3 deletes the five ODM classes and their 9 unit tests (7 OAuth, 2 shared, verified). T21.3.3 and research section 3.2 are aligned; architecture section 2 row now reads "DBAL twins added; ODM classes deleted, S33.3, S33.10".
- **Item:** 2. Guard methods
  - What was done: T33.4.2 and T33.4.9 implement every interface method, guards included, as the single statements of `US-ADR-3`, so the alias switch in T33.4.3 is complete; T33.8.1, T33.8.2 and T33.8.6 open with "Prove that ... (implemented in S33.4) are single statements returning affected rows, and fix any that is not". S33.4 title now says eleven repositories.
- **Item:** 3. `MongoDBWriteResultCounter`
  - What was done: T33.8.3 states that no Doctrine repository uses it, counts come from `executeStatement`, and the class is deleted with the MongoDB repositories in T33.10.3; the architecture row points to S33.10.
- **Item:** 4. MongoDB unit tests
  - What was done: T33.4.5 keeps the 15 `tests/Unit/User/Infrastructure/Repository/MongoDB*.php` and the 4 `tests/Unit/OAuth/Infrastructure/Repository/MongoDB*Social*Test*.php` files until T33.10.3, which deletes them with their classes; T33.4.5 adds unit tests for the new Doctrine repositories (100 percent lines, MSI 100) and adapts the 13 `CachedUserRepository*` files that
    reference the ODM or MongoDB. At HEAD 14 such files exist and the one that does not reference MongoDB is `CachedUserRepositoryFindByIdTestCase.php`; only `CachedUserRepositoryTestCase.php` mentions `DocumentManager` by name.
- **Item:** 5. S33.6 dependency
  - What was done: S33.6 now depends on S33.3 and S33.4 (T33.6.2 and T33.6.3 extend `DoctrineUserRepository` of T33.4.1). Section 4 independence sentence lists S33.4 and S33.6 as dependent; effective wave of S33.6 is 5 (no critical-path change: S33.10 in wave 6 already waits for S33.6); architecture section 5 graph and extra-edge list and readiness (five extra edges) updated.
- **Item:** 6. Aliases
  - What was done: T33.4.3 files column: `config/services.yaml` lines 398 to 439 cover the nine User-context repositories (the `MongoDBUserRepository` block, the `CachedUserRepository` inner service and eight interface aliases) and new explicit aliases for `SocialIdentityRepositoryInterface` and `UnlinkedSocialIdentityRepositoryInterface`, auto-aliased today by their single
    implementation (verified in the file).
- **Item:** 7. `deleteByUserId`
  - What was done: Research 3.5 and the architecture `US-ADR-3` sentence: `revokeBySessionId`, `revokeOtherActiveByUserId`, `supersedeActiveBySessionId` and the `RecoveryCode` `deleteByUserId` clear the class when rows changed; `PasskeyCredential` `deleteByUserId` clears it unconditionally; `EmailChangeRequest` `deleteByUserId` never clears it (read in the three repositories at
    `7b81574`).

### Round 3 (third independent review, 11 items)

The third reviewer confirmed the seven corrections above and returned the 11 items below. Every fact was checked
against the tree at `7b81574` first. Counts at that round, unchanged by it: 30 stories, 175 tasks, 34 US-FR, 14 US-NFR, B1 to B34,
F1 to F17, OQ-1 to OQ-8. No file outside `specs/` was touched.

- **Item:** 1. ODM-bound integration tests
  - What was done: T33.1.9 gets the integration-test clause, `tests/Integration/**` and `make integration-tests`; T33.10.6 gets the integration tests, `ProductionConfigValidationTest`, `DBCheckSubscriberTest` and the probe. Grep of `tests/Integration` for `DocumentManager`, `getDocumentCollection` and `MongoDB` differs from the requested list in two places:
    `PasskeyUserDeletionIntegrationTest.php` has no ODM or MongoDB reference (left out), and `MongoDBPasskeyCredentialRecordUsageIntegrationTest.php` uses `DocumentManager` (added). `MongoPersistenceProbe.php` does not exist yet; T33.1.1 creates it.
- **Item:** 2. `AttachLoadTestAccessTokensCommand`
  - What was done: Verified at `src/User/Infrastructure/Fixture/Command/`; moved from T33.5.5 to the Files column of T33.4.10 (with its unit test `tests/Unit/DataFixtures/Command/AttachLoadTestAccessTokensCommandTest.php`) and `make smoke-load-tests`.
- **Item:** 3. `ProductionSecretsConfigurationListener`
  - What was done: Research section 6 now says it refuses prod requests and commands when the `MONGODB_URL` password is empty or the committed `secret` (verified in the class and its `services.yaml` argument). T33.3.9 keeps `MONGODB_URL` and the `mongosh` creation and adds a `DATABASE_URL` password to `PASSKEY_CI_PRODUCTION_ENV`; T33.10.6 ports the listener and drops them.
- **Item:** 4. Setup targets
  - What was done: T33.3.6 and T33.10.2 as asked; `Makefile` added to T33.10.2 Files (the `doctrine:mongodb:*` steps exist in the setup, fixture, reset and passkey targets).
- **Item:** 5. Compose topology
  - What was done: T33.3.1 gets the transitional topology and the file list. Compose files holding `database`: `docker-compose.yml`, `docker-compose.override.yml`, `docker-compose.load-tests.yml` (the memory-tests, prod and schemathesis files do not). It matches the S33 strategy paragraph and RF-3; to close the loop T33.10.6 now also removes the `mongodb` service and the
    `MONGODB_URL` lines of `.env`, `.env.test` and `.env.load_test`.
- **Item:** 6. Deptrac
  - What was done: `deptrac.yaml` has no layer for the `MongoDB\` namespace of `mongodb/mongodb` and runs with `--fail-on-uncovered`, so the request is valid. T33.11.1 is marked **[protected]** with `deptrac.yaml` and `make deptrac`; T14.11.4 removes the layer (text, Files and Verify extended); section 4 human-only list and readiness RF-4 name both. Nothing outside `specs/` was
    edited.
- **Item:** 7. Mail record path
  - What was done: `src/Shared/Infrastructure/Adapter/` exists; T14.2.3 now points there. No other mention of a `Mail` directory exists in the bundle.
- **Item:** 8. Command name
  - What was done: The real name is `app:passkey:assert-production-readiness` (class and Makefile); corrected in T33.3.9 and twice in research (section 3.6 and F17).
- **Item:** 9. Architecture section 2
  - What was done: Internal row story and `doctrine_mongodb.yaml` row as specified.
- **Item:** 10. Readiness section 6
  - What was done: Row for S33.6 added, so five extra edges are listed.
- **Item:** 11. Compose and workflows
  - What was done: S21.1 Grounding corrected: Makefile targets start `kafka` too and only `infection.yml` runs `docker compose up` without it; T14.3.6 now keeps the existing compose Kafka (`apache/kafka:4.1.1`, already in `docker-compose.yml` and `docker-compose.load-tests.yml`) and pins it by digest. No other statement says compose lacks Kafka.

### Round 4 (fourth independent review, 13 items)

The fourth reviewer confirmed the 11 round-3 fixes and the counts. Each fact below was checked against the tree at
`7b81574` first. Counts at that round, unchanged by it: 30 stories, 175 tasks, 34 US-FR, 14 US-NFR, B1 to B34, F1 to F17,
OQ-1 to OQ-8. Only files under `specs/` changed.

| Item         | What was done                                                                                                                                                                                                                                                                                                                                                                                |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. T33.3.1   | `tests/Unit/Config/ProductionSecretsWiringTest.php` added to Files (the test exists and asserts the committed `MONGODB_URL`).                                                                                                                                                                                                                                                                |
| 2. T33.3.8   | Verify now covers the 15 document tables only. Checked: S33.3 creates no `processed_messages`, `mail_deliveries` or `outbox_messages`; T14.2.3 creates `mail_deliveries` and the E13 idempotency table belongs to S14.2, T14.3.3 creates `outbox_messages`. T14.2.3 and T14.3.3 Verify now extend `SchemaTest.php`.                                                                          |
| 3. T33.4.7   | Rewritten with an exact-path allow-list (made exact in round 5, item 1: five OAuth adapters and the nine User repositories and three backfillers); T33.5.2 to T33.5.4 and T33.10.3 remove their entries.                                                                                                                                                                                     |
| 4. T33.4.3   | `src/User/Application/Provider/` exists. REST `Get`, `Patch`, `Put`, `Delete` and the GraphQL item `Query` have no provider today; the GraphQL mutations `confirm`, `create`, `resendEmailTo`, `requestPasswordReset` and `confirmPasswordReset` lack `write: false`. Provider coverage was completed in round 5, item 2. The OAuth resources already have providers. Files column extended. |
| 5. T33.4.10  | The two `tests/Load` scripts exist and contain `doctrine:mongodb:schema:drop` and `create`; T33.10.6 already lists both scripts, so it removes those lines.                                                                                                                                                                                                                                  |
| 6. T33.11.5  | `phpunit.xml.dist` defines one Integration suite over `tests/Integration`; the new target and exclusion are planned, listed in LT-6 (with T33.11.5 as owner), and removed by T14.11.4 (text and Files extended).                                                                                                                                                                             |
| 7. T33.3.2   | Middlewares and `config/packages/messenger.yaml` added; the file has none of them today.                                                                                                                                                                                                                                                                                                     |
| 8. T33.3.9   | `DOCKER_COMPOSE` is the Makefile variable (`docker compose`); the `psql` login step and the migrate step are added.                                                                                                                                                                                                                                                                          |
| 9. T14.1.1   | Load-test compose file and `make smoke-load-tests` added; round 5 item 4 adds `docker-compose.schemathesis.yml` and `make schemathesis-validate`.                                                                                                                                                                                                                                            |
| 10. S14.3    | Depends now includes S14.4. S14.4 depends only on S13.5, so there is no cycle; S14.4 is wave 3 and S14.3 effective wave 5, so no wave or critical-path change. Edge added to architecture section 5 and readiness section 6 (six extra edges) and to the epics section 4 sentence.                                                                                                           |
| 11. T33.11.1 | `ext-mongodb` wording changed to "stays in `frankenphp_base` until T33.10.1 moves it".                                                                                                                                                                                                                                                                                                       |
| 12. T33.6.1  | Verifies the index from T33.3.3 and T33.3.4 instead of creating it.                                                                                                                                                                                                                                                                                                                          |
| 13. T14.3.1  | `ext-rdkafka` is already in `composer.json` and the `Dockerfile`; the task now only requires the shared package and verifies arm64. No other file claims it must be added.                                                                                                                                                                                                                   |

### Round 5 (fifth independent review, 4 blocking items and 3 follow-ups)

The fifth reviewer confirmed 9 of the 13 round-4 items and the counts. Each fact was checked against the tree at
`7b81574` first. Counts at that round, unchanged by it: 30 stories, 175 tasks, 34 US-FR, 14 US-NFR, B1 to B34, F1 to F17,
OQ-1 to OQ-8. Only files under `specs/` changed.

- **Item:** 1. T33.4.7 allow-list
  - What was done: Exact paths. Checked by grep for `->field(`, `$expr`, `updateMany(`, `createQueryBuilder`, `$set`, `$type` and the like: all five OAuth adapters match (`ClientManager`, `AccessTokenManager`, `RefreshTokenManager`, `AuthorizationCodeManager`, `CredentialsRevoker`), as do the nine `src/User/Infrastructure/Repository/MongoDB*Repository.php` files and all three
    backfillers, `EncryptPlaintextTwoFactorSecretsBackfiller.php` included. The two OAuth `MongoDB*SocialIdentity*Repository.php` files and `MongoDBWriteResultCounter.php` have no operators and are not listed. T33.5.2 removes `ClientManager.php`, T33.5.3 `AccessTokenManager.php`, T33.5.4 the other three; T33.10.3 removes the nine repositories and the three backfillers. Round-4
    row 3 matches.
- **Item:** 2. T33.4.3 providers
  - What was done: Operations of `User.yaml` that read the user by `id`: REST `Get`, `Patch`, `Put`, `Delete`, `Post` `/users/{id}/resend-confirmation-email`, the GraphQL item `Query`, and the mutations `update`, `delete`, `setPassword`, `resendEmailTo`, `removeAvatar` (all carry an `id` extra argument or the item security on `object`). Not included: the REST avatar upload and
    removal (both `read: false`), `me` (`read: false`), `confirm`, `confirmEmailChange`, `cancelEmailChange`, `create`, `requestPasswordReset` and `confirmPasswordReset` (token or e-mail arguments). The reviewer's list was complete. Round-4 row 4 matches.
- **Item:** 3. `processed_messages`
  - What was done: Architecture section 3 now says `outbox_messages` is wired by a migration in S14.3 and `processed_messages` by a migration in S14.2; T14.2.2 and T14.3.3 Files list the new migrations (T14.3.3 did not create one). No other text says S14.3 wires `processed_messages`.
- **Item:** 4. T14.1.1
  - What was done: `docker-compose.schemathesis.yml` (its `php` service targets `frankenphp_prod`) and `make schemathesis-validate` added; round-4 row 9 matches.
- **Item:** F1. T14.3.6
  - What was done: Both `docker-compose.schemathesis.yml` and `docker-compose.memory-tests.yml` define `localstack` with the `init-aws.sh` mount, and `scripts/schemathesis-validate.sh` line 157 starts `localstack`; Files and Verify extended (`make schemathesis-validate` and `make memory-tests` are real targets).
- **Item:** F2. T33.3.9
  - What was done: Makefile line numbers checked: line 50, `passkey-production-readiness` at 476 to 479 and `passkey-ci-production-readiness` at 484 to 493.
- **Item:** F3. T33.6.2
  - What was done: Reworded: the mapping is added in T33.4.1; this task adds the B1 and B4 assertions on PG.

### Round 6 (automated review of the head commit, 8 findings, and 5 follow-ups from round 5)

An automated reviewer raised 8 comments on the head commit of the pull request. Each was checked against the
repository and the other artifacts first. Counts at that round, unchanged by it: 30 stories, 175 tasks, 34 US-FR, 14 US-NFR, B1 to
B34, F1 to F17, OQ-1 to OQ-8. Only files under `specs/` changed.

- **Finding:** P2-1 export and verify scope
  - Disposition: valid; one policy now. `LegacyStoreReader` owns the eligibility and exclusion policy used by both commands: expired or consumed passkey challenges, users with a plaintext 2FA secret (the secret is in the `users` collection, per the backfiller) and their dependents are excluded; the verifier compares eligible-set counts, hashes and checksum and verifies the
    excluded set against an exclusion report separately
  - Where: architecture US-ADR-14 and US-ADR-4; prd US-FR-28, US-FR-29; epics T33.11.1 to T33.11.3, S33.11 and S33.12 AC, T33.10.3, S33.10 AC
- **Finding:** P2-2 `Aws` Deptrac layer
  - Disposition: valid, with one correction: the layer is the single namespace collector `.*Aws\\.*` with entries for `Application` and `Infrastructure` (no separate SQS or SES parts), and only `Infrastructure` classes import `Aws\` today. Text now: SQS and SES transports removed; with OQ-8 keeping S3 the `Application` entry goes and the layer is narrowed to the avatar-store
    paths, otherwise the whole layer goes; `deptrac.yaml` changes only through maintainer approval
  - Where: prd US-FR-9; epics T14.5.5; architecture US-R6; readiness C3
- **Finding:** P2-3 brief "no AWS SDK"
  - Disposition: valid; sections 2 and 4 are conditional on OQ-8, as the success criterion already was
  - Where: product-brief sections 2 and 4
- **Finding:** P2-4 US-FR-25 wording
  - Disposition: valid; "guarded conditional writes (`UPDATE` or `DELETE` with predicates, or `INSERT ... ON CONFLICT DO NOTHING`)"; S33.8 header text and AC cover the tombstone insert
  - Where: prd US-FR-25; epics S33.8
- **Finding:** P3-1 research row number
  - Disposition: valid; `passkey_challenges` is row 13 (the 12 to 15 range in section 3.1 was already right)
  - Where: research section 3.1 row 5
- **Finding:** P3-2 `543dac3` in readiness
  - Disposition: valid; the evidence column and the reviewed-commit lines now name `7b81574`. Every cited line number was re-checked at that tree and still holds (`RefreshTokenCommandHandler` 197 and 260, `security.yaml` 20, `services.yaml` 348 to 373, 398 to 439, 536, 635, 790 to 809, `MongoDBUserRepository` 57, `.claude/php-sdlc.yml` 13, 14, 77)
  - Where: implementation-readiness header and section 2
- **Finding:** P3-3 broken sentence
  - Disposition: valid; replaced by "The automated review in section 6 was followed by the independent rebaseline and follow-up review in section 7." Section 6 holds the 14-finding round and section 7 the rebaseline and the later reviews, so it matches
  - Where: run-summary section 1
- **Finding:** P3-4 tool name
  - Disposition: valid; the reviewer is identified by role only; a search of the bundle for tool, vendor and model names finds none other than paths and the branch identifier
  - Where: run-summary section 6

| Follow-up                       | Applied                                                                                                                                                                                                                                                                          |
| ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. S14.2 before S33.4           | documented rather than reordered (reordering would push S14.2, S14.3 and S14.5 one wave later): the window, its end (S33.4 merge), why it is safe (no switch inside it, at-least-once as today) and the split of the T14.2.6 cases are in architecture US-ADR-9 and the S14.2 AC |
| 2. T33.6.2                      | Files name `DuplicateEmailMappingTest.php`; Verify no longer repeats the B1 to B4 pinning of T33.4.1                                                                                                                                                                             |
| 3. T33.4.7                      | Verify states the full pattern list                                                                                                                                                                                                                                              |
| 4. SQS references until T14.5.2 | noted in T14.3.6; T14.5.2 Files add `.env` keys and `tests/Unit/Config/SqsClientConfigTest.php`                                                                                                                                                                                  |
| 5. memory-tests workflow        | named in the T14.3.6 Verify (`.github/workflows/memory-tests.yml`, `COMPOSE_FILE` verified)                                                                                                                                                                                      |

An independent reviewer that wrote neither the bundle nor the round-6 fixes confirmed every item above against the
repository (no blocking defect). Two of its one-line suggestions were applied (the product brief names the `Aws` layer as
removed or narrowed; the P3-4 row excludes paths and the branch identifier); the remaining notes (US-ADR-4 wording, and
naming the excluded user ids in the A1-false cutover decision of T33.12.1) are recorded as follow-ups.

## 8. Parity amendment of 2026-12-07

Request: make the Kubernetes migration give user-service the same or better capability than the legacy AWS
stack, following the org plan (E14 now 18 stories and 51 days, E36 parity stories, decisions P-D1 to P-D10).
Only the bundle files were edited, names unchanged. No commit, push or GitHub comment was made.

| Area                 | Change                                                                                                                                      |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Stories              | S14.14 to S14.18 added (3, 3, 1, 3, 2 days in the org plan); S14.3, S14.4, S14.7, S14.10, S14.12, S14.13 amended with new tasks             |
| Test gate            | three layers in `epics.md` section 3: `ci-release` before publish, verify Job as pre-promotion analysis, prod post-sync smoke with rollback |
| New ids              | US-FR-35 to 45, US-NFR-15 to 18, US-ADR-16 to 19, US-R8 to R12, OQ-9 to OQ-12, F18 to F20, A4, A5                                           |
| Parity trace         | `epics.md` section 7: 42 audit rows, each mapped to a story, task or accepted residual                                                      |
| Contradictions fixed | previews (P-D2), pager (P-D4), vmui (P-D5), environment name, wave table                                                                    |
| Totals               | 35 stories, 213 tasks; E14 51 days, user-service 107 days, plus about 8 days of repo overage not agreed with the org                        |
| Readiness            | self-check re-run (`implementation-readiness.md` section 2b); **an independent review of the amendment is still required (C6)**             |

### Round 7 (automated review of the parity commits, 7 findings, and the line-length failure)

1. The client reference of access tokens and authorization codes has no foreign key and no cascade, in one rule:
   `architecture.md` section 3 and `US-ADR-2`, `research.md` F6, `epics.md` T33.2.3, T33.5.2 and T33.5.7.
2. `US-ADR-18` no longer cites the in-app sign-in limiters after a Valkey loss: they use `cache.app`, the same
   store; the bound is the gateway edge rate limit and the fail-closed rule.
3. `prd.md` section 3 gains the row FR-86, corrects the rows NFR-33 and NFR-34 and adds the missing US-FR-35, US-FR-41, US-NFR-15 and
   US-NFR-18 links.
4. The parity rows of `implementation-readiness.md` section 4 now mirror the PRD mappings and the story traces.
5. The command-results table of section 4 shows the counts of the amended bundle.
6. Section 5 marks C4 closed and lists C6 as open.
7. OQ-9 is a proposal for the owner; the platform bundle calls the same 99.5 percent a planning assumption.

Formatting: the seven files keep every line within 400 characters (the markdown line-length limit of the
repository linter). Tables whose padded rows exceeded it are written as lists, one item per row, with the same
ids, counts and cross-references; Prettier and markdownlint pass on the seven files.

### Round 8 (second automated review of the parity commits, 9 findings)

Each finding was checked against the bundle at the head commit and, where it cites code, the user-service tree.

1. Client foreign key (`architecture.md`, US-ADR-2): VALID at 1007c5a, fixed in the previous round. The client
   reference has no foreign key and no cascade; no "foreign key without cascade" alternative remains.
2. `research.md` F6: VALID at 1007c5a, fixed in the previous round (no cascade, OQ-7 option A).
3. Parity mappings of `implementation-readiness.md`: VALID at 1007c5a, fixed in the previous round from the PRD rows.
4. C6 in the open items: VALID, listed; this round adds the deadlines (OQ-9 before S14.15, OQ-10 before the first prod
   promotion).
5. IR-U02 row of `implementation-readiness.md`: VALID. It still said the decision was open as C4. It now says
   closed, decided 2026-12-06, option A, no cascade.
6. Rollback after the freeze is lifted (`epics.md` T14.11.3): VALID. After the lift PostgreSQL holds writes that the
   old store lacks. Chosen option: the rollback window ends when the freeze is lifted (point of no return, recorded
   on #572); later recovery is forward only. Changed: T14.11.1, T14.11.3 and its AC, `US-ADR-14` rollback paragraph,
   US-FR-15.
7. Load runner in the verify Job: VALID. `tests/Load/run-smoke-load-tests.sh` runs every scenario through
   `run-scenario-suite.sh`, and `execute-load-test.sh` uses `docker compose exec` and the JWT private key
   (`generate-service-token.sh`). New task T14.14.10 (deployed runner with scenario list, API-created fixtures, sealed
   OAuth client secret, bats tests) and a Given; T14.14.4 points at it.
8. Audit fields: VALID. `AccountLockedOutEvent` has `email` and counters only, `RefreshTokenRotatedEvent` has
   `sessionId` and `userId`, `SignInFailedEvent` has `email` and `ipAddress` but no user id. New task T14.18.5 adds
   `ipAddress` to the first two and a nullable `userId` to the third, keeps the allow-list and the salted hash, and
   tests the three event types; T14.18.2 and the AC are aligned.
9. Legacy export exclusion: VALID. `US-ADR-14` rule (c) now lists the dependents by logical user id, transitively
   (sessions to refresh tokens, access tokens to refresh tokens), once in `LegacyStoreReader::classify`; T33.11.1,
   its AC and US-FR-28 are aligned.

Follow-up on 9: `user_identifier` holds the e-mail (`AuthorizationUserDto::getUserIdentifier()`,
`CredentialsRevoker`); the matching rule for OAuth tokens was then replaced in round 9 (item 4).

Counts after this round: 35 stories, 213 tasks (T14.14.10 and T14.18.5 added), 45 US-FR, 18 US-NFR, 19 US-ADR,
12 OQ, 20 F, 34 B. The command table of section 4 renders as a table again (two cells on every row).

### Round 9 (third automated review of the parity commits, 3 findings and a re-opened one)

1. US-NFR-18 against S14.15: VALID. The platform rule (org S36.17) is that a runtime alert gives a Slack message and a
   GitHub issue, for every alert, so the NFR is right and the test was too narrow. T14.15.5 is now a routing test over
   every alert rule of the chart (severity and `runbook_url` matched by the platform routing tree, one message and
   one issue per severity, Slack down still opens the issue) and the S14.15 AC has a Given for it. No task added.
2. Rollback paragraph of `US-ADR-14`: VALID. The import and the outbox replay write to PostgreSQL before the lift. The
   wording now separates migration writes (copies of the old store) from live application writes (none while the freeze
   is held); T14.11.3 and US-FR-15 say the same.
3. Prettier claim in section 4: VALID. The `Makefile` pins `prettier@3.5.3` for the OpenAPI spec only. The lint job log
   prints `[MARKDOWN_PRETTIER] prettier: 3.8.4` for the repository's lint workflow (`.github/workflows/code-lint-and-prettify.yml`),
   so the row cites that log. Run with 3.5.3 the files differ by two blank lines after lists in `epics.md`; with 3.8.4
   they pass.
4. Re-opened exclusion finding (`US-ADR-14`): VALID. An access token has `expiry` but no issue time, `users` has no
   address-start timestamp, and `email_change_requests` is deleted on confirmation, so no data separates an excluded
   user's old address from an eligible user's current one. Safe default chosen: no user-bound OAuth access token, code or refresh
   token is imported; each is an excluded record with the reason `ambiguous OAuth identity`, counted in the exclusion
   report; verify checks none is in the target and does not count them as eligible. Cost: OAuth users sign in once.
   `US-ADR-14`, T33.11.1, the S33.11 AC fixture (a reassigned old address with a token) and US-FR-28 are aligned.

Amendments to item 4 after review: only user-bound rows are excluded (a client-credentials token has a null
`user_identifier`, is not ambiguous and is imported, and the fixture has one); the product brief now says that
user-bound OAuth tokens and codes are not carried over under A1-false; T14.11.1 announces the one-time sign-in and
T33.12.3 and its AC report the excluded OAuth rows by reason. The Prettier row now cites the `[MARKDOWN_PRETTIER]` line.

Second amendment to item 4: `AccessTokenManager::clearExpired` nulls `accessToken` on refresh tokens whose access
token expired, so many live user-bound refresh tokens have no access token to follow. Every `oauth2_refresh_tokens`
row is now excluded as `ambiguous OAuth identity` (the client-credentials grant issues none), and the fixture has a
refresh token with a null `access_token` that must land in the exclusion report.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 10 (fourth automated review of the parity commits, 2 findings)

1. `US-ADR-14` listed exclusion categories (a) to (c) only, and (c) covers dependents of an excluded user, while the
   OAuth rule excludes user-bound OAuth rows of every user: VALID. The OAuth rule is now its own category (d),
   `ambiguous OAuth identity`, for every user, stated as the rule first and the reason after it. T33.11.1 lists (a) to
   (d) in that order, US-FR-28 names the four categories, and the S33.11 and S33.12 AC refer to category (d); the
   S33.12 Given now says "every OAuth refresh token", as T33.11.1 does.
2. US-FR-28 was one run-on sentence: VALID. It now states the policy with its four categories, then the OAuth
   exclusion (rule, then the e-mail reason, refresh tokens included), then the client-credentials carve-out.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 11 (fifth automated review, 8 findings, checked against the head 8b94d85)

1. Distribution key of the token tables (`architecture.md` section 3): VALID. US-FR-19 asks every per-user table for an
   indexed user id; `auth_refresh_tokens` has only `session_id` (`config/doctrine/User/AuthRefreshToken.mongodb.xml`).
   It now gets `user_id` (copied from the session, indexed). The OAuth tables keep `user_identifier` (the e-mail) and
   `oauth2_refresh_tokens` has no user column: recorded as a justified exception (rows are short-lived and the user-bound
   ones are excluded at the A1-false switch); T33.2.4 and US-FR-19 say so.
2. One `event_id` for three events: VALID. `ConfirmEmailChangeCommandHandler::completeChange` passes one generated id to
   the three events and `DomainEventEnvelopeFactory` copies it. A delivery is now identified by `(event_id, event_type)`
   (Event identity paragraph of `US-ADR-9`); `processed_messages`, `mail_deliveries`, the Message-ID, `US-ADR-19`
   (redrive), T14.2.3, T14.3.7 (with the three-event test), T14.3.9, T14.17.2, the S14.3 AC and US-FR-5 and the
   acceptance of US-FR-6 use the pair.
3. Egress test without the avatar store: VALID (US-NFR-7 lists it). T14.13.3 now includes the S3 endpoint.
4. Scheme in the deployed runner: VALID. `tests/Load/utils/utils.js:18` hardcodes `http://`. T14.14.10 adds `API_SCHEME`
   (default `http`), set by the runner from `verify.k6.scheme`, and names `utils.js` in its files.
5. `createUser` accounts never deleted: VALID (`createUser.js` keeps no identity; the teardown only clears MailCatcher).
   The deployed list leaves `createUser` out (T14.14.4, five scenarios) and the runner registers and deletes its own
   `smoke-` accounts; registration load stays in the compose load tests. The MailCatcher cleanup is untouched.
   The runner also writes the users file of `signin`, `getUser` and `refreshToken` itself from its own sign-ins and runs
   neither `prepareUsers.js` nor `app:load-test:attach-access-tokens` (`execute-load-test.sh`), so no other account exists.
6. `oauth.js` pool of 20 clients: VALID (`oauthClientPoolSize = 20`). The scenario reads `OAUTH_CLIENT_POOL_SIZE`
   (default 20) and the runner sets it to 1 with the single test client.
7. Evidence revision in `implementation-readiness.md`: VALID. The three checks of the amended bundle now say "on this
   bundle at the head of the pull request"; the code facts stay at `7b81574`.
8. Org mapping rows: VALID. FR-65, FR-66, FR-73 and NFR-21 now list every requirement and story that the PRD maps
   (US-FR-22, US-FR-13, US-FR-4, US-NFR-12, US-FR-17, with their stories), in `prd.md` section 3 and the readiness table.

Counts after this round: 35 stories, 213 tasks (no task added; T14.14.10 and T14.3.7 were extended), 45 US-FR, 18 US-NFR,
19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 12 (review of the round 11 commit, 3 findings)

1. `mail_deliveries` predicates (`architecture.md`, US-ADR-9): VALID. The takeover, mark and release statements and the
   follow-up read filtered on `event_id` and `subscriber` only, so a second event of one command could touch the first
   one's record. Each now names `event_type = :t`, the `ON CONFLICT` target already had it, and the blanket
   parenthetical is gone.
2. Audit line fields: VALID. The Event identity paragraph says the audit line uses the pair, but the field lists did not
   carry `event_type`. It is added to the US-ADR-17 list, T14.18.2 and the audit requirement of `prd.md` (US-FR-42).
3. US-NFR-13: VALID. It still said every tenant-scoped table carries the user id. It now points to the OAuth token table
   exception recorded for US-FR-19, and the readiness row says the same; the epics task T33.2.4 already states it.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 13 (automated review against 8b94d85, 3 findings, checked at 6b68b58)

1. S33.11 AC fixture: VALID. One sentence mixed the excluded records with the imported client-credentials token. It now
   names the excluded records by category ((a) challenges, (b) the plaintext 2FA user, (c) its session, refresh token and
   recovery code, (d) the OAuth tokens and refresh tokens) and keeps the client-credentials token as imported, eligible
   and compared by hash.
2. "Drain queues to 0": VALID. `UserRegisteredBatchMessageHandler` calls `userRepository->save()` and only then
   `$ack->ack()`, so a job in flight is not yet in the store. T14.11.1 now stops the registration consumer
   (`insert-user-batch`) until the switch and defines the gate (zero visible messages, zero unacknowledged or in-flight
   jobs) before the dump. The general drain stays: `config/packages/messenger.yaml` also routes `send-email`,
   `notification-events` and `domain-events` with their failure queues, so those are drained to 0 and the failure queues
   reviewed before the switch (they do not write the user store, so they need not hold the snapshot gate). The S14.11 AC
   has a Given for each, and the drain paragraph of `US-ADR-14` and US-FR-15 say the same.
3. Survival claim in `product-brief.md`: VALID. Sessions, refresh tokens and recovery codes of users excluded under the
   maintainer decision (category (b)) and of their dependents (category (c)) are not exported. The cell now says so and
   keeps the OAuth carve-out; the top-line sentence of the brief carries the same qualifier.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 14 (review of the drain gate, 1 finding)

1. The gate stopped the `insert-user-batch` consumer first and then asked for zero visible messages: VALID. With the
   consumer stopped, nothing can empty the queue, so the gate could never hold. The sequence is now: the freeze stops new
   registrations; the consumer keeps running until the queue shows zero visible messages; it is then stopped and stays
   stopped until the switch; its in-flight jobs finish and are acknowledged; the gate holds on two zero counts (visible
   messages, unacknowledged or in-flight jobs); only then does the dump start. The handler is a batch handler that
   acknowledges after `save()` when its batch is flushed (`UserRegisteredBatchMessageHandler`), so the runbook waits for
   no in-flight job rather than assuming a flush, and the rehearsal task T14.11.2 (Verify) and a Given of the S14.11 AC check a batch smaller than the batch size (the
   flush rule of the Messenger batch trait is not readable in this checkout, which has no vendor tree, so it is left to
   that rehearsal check; no flush rule is stated as fact). Changed: T14.11.1, T14.11.2, the drain paragraph of `US-ADR-14`,
   US-FR-15 and the S14.11 AC.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 15 (review of the dump gate and of what exclusion loses, 2 findings)

1. `domain-events` exempted from the dump gate: VALID, as a defensive gate. `config/services.yaml` aliases
   `EventBusInterface` to `InMemorySymfonyEventBus`, which runs subscribers inside the request, and nothing wires
   `ResilientAsyncEventBus`, so the transport is normally empty today. But `DomainEventMessageHandler` runs every
   `app.event_subscriber` subscriber for each envelope on it, so the gate covers a message already queued and a later
   switch to the async bus. Subscribers that write the user store: `UserConfirmedEventSubscriber` (deletes a token through
   `TokenRepositoryInterface`), `EmailChangeRequestedEventSubscriber` (`deleteByUserId` then `save`) and
   `UserRegisteredEventSubscriber` (saves the confirmation token through `SendConfirmationEmailCommandHandler`,
   `tokenRepository->save`). A message handled after the dump would change the old store and leave PostgreSQL behind.
   `send-email` (the mailer
   handler) and `notification-events` (`PublishAccountNotificationMessageHandler`, which publishes to the company bus)
   do not write the store, so they stay switch-only. Now: the freeze stops the producers, the old worker consumes
   `domain-events` until zero visible and zero in-flight messages, and `failed-domain-events` is reviewed and empty
   before the dump. Changed: T14.11.1, T14.11.2 (Verify), the drain paragraph of `US-ADR-14`, US-FR-15 and the S14.11 AC.
2. Exclusion understated in `product-brief.md`: VALID. Under `US-ADR-14` (b) the `users` row is never imported, so the
   user loses the account itself, and (c) removes the dependents by logical user id: sessions, refresh tokens (through
   the session), password reset tokens, pending 2FA, recovery codes, social identities, social identity unlinks, email
   change requests, passkey credentials and challenges. Both brief entries now list them. Notification: the exclusion
   report (T33.11.2, counted in T33.12.3) lists the records for the maintainer decision. No task told an excluded user,
   so the existing T14.11.1 announcement is extended (no new task, counts unchanged): before the freeze the runbook
   e-mails every user listed under (b) in the exclusion report that the account is not carried over and how to register
   again or contact support. `US-ADR-14` states it next to the (b) maintainer decision, and the brief points to T14.11.1.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 16 (review of the dump gate, 3 findings)

1. In-flight requests during the dump: VALID. The freeze at the gateway route stops new requests, but requests the old
   pods had already admitted can still write the user store synchronously while the dump runs. A gateway request count
   has no provisioned source in the repository, so the gate is observed pod-side instead: after the freeze, in parallel
   with the queue drain, the old release's web instances are stopped (scaled to zero) under graceful shutdown (SIGTERM,
   the drain and grace period of US-NFR-3), and the dump requires zero running old web instances. A request that
   outlives the grace period is never treated as done: the runbook aborts the cutover (old web instances restored,
   freeze lifted, old store authoritative); the request timeout is only an alarm for that abort. Rollback while the
   freeze is held also scales the old web instances back up (T14.11.3, architecture rollback paragraph).
2. Shared worker: VALID. `infrastructure/supervisor/supervisord.conf:14-15` runs one `messenger-consume` program (10
   processes) for `send-email`, `insert-user-batch` and `domain-events` together. The runbook keeps it running until
   `insert-user-batch` and `domain-events` both show zero visible messages, `failed-domain-events` is reviewed and empty
   and `send-email` is 0 too, then stops it with its in-flight jobs acknowledged before the dump. `notification-events`
   is a separate program and stays switch-only. Changed: T14.11.1, T14.11.2 (Verify), T14.11.3, the drain and rollback
   paragraphs of `US-ADR-14`, US-FR-15 and the S14.11 AC.
3. Remaining switch-only wording: VALID. US-FR-15 still stopped the registration consumer alone at zero and called
   `send-email` switch-only. It now matches T14.11.1 and `US-ADR-14`: the shared worker is stopped only when
   `insert-user-batch`, `domain-events` and `send-email` are zero and `failed-domain-events` is reviewed and empty; only
   `notification-events` (with the `failed-send-email` and `failed-notification-events` review) is switch-only. A
   `send-email` backlog that does not clear is covered by the 15-minute freeze alarm and the rollback. The bundle was
   grepped for other registration-consumer-only or `send-email` switch-only wording; the S14.11 AC switch Given stays
   true (a message left on `send-email` still blocks the switch).

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 17 (review of the abort and rollback path, 1 finding)

1. Abort leaves the shared worker stopped: VALID. The drain gate stops the shared `messenger-consume` worker before the
   dump, but the abort clause only restored the old web instances and lifted the freeze, so `send-email`,
   `insert-user-batch` and `domain-events` would stay unprocessed. On an abort, and on a rollback while the freeze is
   held, the order is now: restart the worker and confirm it is consuming, restore the old web instances, confirm both
   are healthy, then lift the freeze or route back, so no traffic is accepted while background processing is down; the
   old store stays authoritative. The T14.11.2 Verify and the S14.11 AC check that the worker is consuming again before
   the freeze is lifted. Changed: the `US-ADR-14` abort clause and rollback paragraph, T14.11.1, T14.11.2, T14.11.3, the
   S14.11 AC and US-FR-15.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 18 (automated review of 926d357, 5 findings)

1. Delivery identity of the e-mail change: VALID. `EmailChangeRequestedEventSubscriber::__invoke` calls
   `mailer->send` twice, the confirmation to `newEmail` and the notice with the cancellation link to `oldEmail`, so one
   `(event_id, event_type, subscriber)` key would suppress the second mail once the first is `sent`. `mail_deliveries` now
   has a stable `message_role` (`confirm_new_address`, `notice_old_address`, `default`; never an address) in the unique
   key, every predicate and the `Message-ID` hash. Changed: `US-ADR-9`, `US-ADR-19`, T14.2.3, T14.2.6, the S14.2 AC and
   US-FR-5.
2. Tokens and the sent mark in different transactions: VALID. The subscriber creates two random tokens, calls
   `deleteByUserId` and `save` (store writes) and only then sends, and the plan marks `sent` on a separate connection,
   so a rollback of the handler after a committed mark would suppress the retry while the stored tokens differ from the
   delivered link. The token state and a `pending` intent row with the rendered payload now commit in one transaction,
   mail is sent only from the committed intent, and a retry reuses it and never regenerates tokens. The payload holds raw
   link tokens, so it is stored encrypted with the existing 2FA secret mechanism (`TwoFactorSecretEncryptorInterface`,
   `TWO_FACTOR_ENCRYPTION_KEY` from the mounted Secret, both in the repository and in the key rules of `prd.md`), never
   logged and set to NULL at the mark. Because `processed_messages` commits in the same transaction as the intent rows, a
   redelivery after a crash following the commit is skipped and would strand the row, so a mail relay loop in the existing
   outbox relay worker (T14.3.3) sends due `pending` rows and expired `claimed` rows; the handler's own send is the fast
   path and only acknowledges when it loses the claim. The table has `attempts` and `next_attempt_at` (a release sets
   `pending`, `attempts = attempts + 1` and `next_attempt_at = now() + backoff(attempts + 1)` on the old row, with `backoff(n) = min(base * 2^(n-1), cap)`). The purge (a third cleanup command added to the CronJob of
   T33.7.2, part of T14.2.3, no new task) deletes only rows the relay could not send before the longest token lifetime. T14.4.10 adds
   `user_service_mail_delivery_oldest_due_age_seconds` and `user_service_mail_deliveries_purged_total`, and the T14.15.1 alert fires on the age passing a
   threshold well below the token lifetime and on any increase of the counter. `mail_deliveries` lives in the PostgreSQL
   store, not in the old store being cut over, so the cutover drain needs no relay rule. Tests and an AC cover crash
   before commit (the retry re-runs step 0), crash after send and crash after commit with the redelivery skipped (the
   relay sends). T14.11.2 now records a time budget per step. The S33.7 task table is kept as a table (the wording of
   T33.7.2 was shortened so the row stays within the line limit).
3. Delayed messages: VALID. `config/packages/messenger.yaml` gives `send-email` and `domain-events` a retry strategy of 3
   retries from 60 s with multiplier 2 (60, 120, 240 s), and research records both on SQS, where a delayed message is
   neither visible nor in flight. Every gate count is now visible plus in-flight plus delayed, read on two consecutive
   reads at least 240 s apart because SQS counts are approximate. Changed: T14.11.1, T14.11.2, the S14.11 AC, `US-ADR-14`
   and US-FR-15.
4. FR-58 row of the readiness table: VALID. `prd.md` maps US-FR-8 to S33.10, US-FR-10 to S28.2, US-FR-11 to S14.13 and
   US-FR-13 to S21.1 besides the S14.x stories. The row now lists S14.13, S21.1, S28.2 and S33.10.
5. Web shutdown in parallel with the drain: VALID. A request admitted before the freeze (a password reset) could enqueue
   `send-email` after the worker stopped. The order is now: freeze; old web instances stopped and observed at zero;
   only then the final worker drain to zero counts; worker stopped with in-flight jobs acknowledged; dump. The worker may
   run during the web shutdown, but its final stop follows it. The abort and rollback order of round 17 is unchanged.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 19 (automated review of a92cba1, 4 findings)

1. Payload lacks the recipient: VALID. `EmailFactory::create()` (`src/User/Infrastructure/Factory/EmailFactory.php`) takes
   `$sendTo`, the subject, the content and the template, so a payload of subject and body could not rebuild the mail after
   `processed_messages` skips a redelivery. The encrypted payload now also holds the recipient address and the template
   name and the template context (`additionalContext`, which carries the link and the raw token, for example `token`, `resetUrl` and `confirmationUrl`); it stays encrypted with the 2FA mechanism, never logged and NULL at the mark, and the mail is rendered at send time.
2. Purge without an immutable age: VALID. `next_attempt_at` moves on every release. `mail_deliveries` gains an immutable
   `created_at` (set at the intent insert) and the purge selects `pending` and `claimed` rows by it.
3. Message-ID identity: VALID. The Event identity paragraph said the Message-ID uses the pair; it now states
   `sha256(event_id . event_type . subscriber . message_role)`.
4. "Defensively" clause of T14.2.3: VALID. It is replaced by the step-0 lookup that reuses committed intents whenever they
   exist and never regenerates tokens.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 20 (automated review of 07812be, 2 findings)

1. Raw token in the payload versus US-NFR-11: VALID. `PasswordResetToken` stores only a SHA-256 hash and its comment says
   the plain token is never persisted, so the encrypted mail-intent payload would be the one place a raw token is stored.
   The mail must carry the raw token, so this is recorded as a bounded exception rather than a redesign: US-NFR-11 and
   US-FR-5 name the payload as the only place, with its controls (encrypted with the 2FA mechanism and key from the
   mounted Secret, never logged, NULL at the mark, purged by `created_at` at the longest token lifetime), and the token
   tables still hold only the hash. The residual risk (a holder of the 2FA key with read access to a pending row can
   recover a live token until the send or the purge) is stated once, in the US-ADR-9 payload paragraph.
2. Purge without an index: VALID. The purge filters by `created_at` and sent rows are retained. T14.2.3 now adds a partial
   index on `created_at` where `status` is `pending` or `claimed` to its migration, and its Verify asserts the index and
   that the purge query uses it; the US-ADR-9 column list mentions it.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 21 (automated review of 40d30e6, 2 findings and the follow-up threads)

1. "Only place a raw token is stored": VALID, and two earlier fixes were rejected. Three events carry a plaintext token:
   `PasswordResetRequestedEvent` (`token`), `PasswordResetEmailSentEvent` and `ConfirmationEmailSentEvent` (`tokenValue`),
   all in `src/User/Domain/Event/`; `UserConfirmedEvent.tokenValue` is a SHA-256 digest and `EmailChangeRequestedEvent`
   carries no token. Today they travel on the in-memory bus, so excluding them from `user.events.v1` would have stopped all
   reset and confirmation mail, and mail on `send-email` (`user.mail.v1`) would carry the token through a broker. Final
   design: the token never enters an event or a broker. The reset token is created and saved by
   `RequestPasswordResetCommandHandler`, so that handler is the reset writer; `SendConfirmationEmailCommandHandler` is the
   confirmation writer; `EmailChangeRequestedEventSubscriber` is the e-mail change writer. Each writes the encrypted
   `mail_deliveries` intent in the same transaction as the token save. The three events drop the token and flow through
   the outbox and `user.events.v1` like any other event; `PasswordResetRequestedEventSubscriber` and
   `SendPasswordResetEmailCommandHandler` are removed. Request-time writers (the reset request, and the resend paths
   `ResendEmailProcessor` and `ResendEmailMutationResolver`) use a transaction of their own and skip the fast path, so the
   uniform 204 of the reset request keeps its constant response time (CWE-208) and the relay sends. For command-handler
   writers the step-0 lookup is a no-op (the event id is minted per attempt) and recovery relies on the transaction plus
   the relay. The send goes over SMTP through the Symfony Mailer `TransportInterface` (US-FR-9 `MAILER_DSN`, the SMTP
   timeout of US-FR-3), never through `send-email` or `user.mail.v1`. The encrypted payload is the one raw-token store, with
   its own clearing rule (NULL at the mark, purge by `created_at`). T14.2.3 owns the change and its Verify (one mail per
   reset or confirmation, no raw token in any outbox row, topic message, DLQ entry or log line, and an unchanged reset
   response time for existing and unknown users); no task is added. `PasswordResetEmailSentEvent` had no producer left
   (only `SendPasswordResetEmailCommandHandler` called `PasswordResetEmail::send`), so `RequestPasswordResetCommandHandler`
   records it with a token-free payload in the transaction of the token save and the intent, with the intent's `event_id`;
   `SendPasswordResetEmailCommand`, its factory and interface, `SendPasswordResetEmailCommandHandler`,
   `PasswordResetRequestedEventSubscriber` and `PasswordResetEmailSentEventSubscriber` are removed (the latter only sent and
   logged), and `ConfirmationEmailSentEventSubscriber` loses the send (its currency check and log line move to the
   relay). The Behat token source `PasswordResetTokenRecorder` read `PasswordResetRequestedEvent->token`; it is replaced
   by a reader of the MailCatcher service already in the compose files, parsing the token from the reset link, so
   `password_reset.feature` stays pinned. The deployed smoke suite only requests a reset (204) and needs no token, and
   deployed test and prod mail goes to SES, so no sink is used there. The unit tests of the removed and changed classes
   are listed in the T14.2.3 Files.
2. Sent rows without retention: VALID. The purge now also deletes `sent` rows by `sent_at` after a fixed 30-day window,
   never below the 14-day dead-letter retention of US-ADR-19 (the longest redrive horizon in the bundle, which defines no
   `processed_messages` retention). T14.2.3 adds a partial index on `sent_at` where `status` is `sent`, and the Verify
   asserts both partial indexes, their use and the retention delete.

3. Confirmation currency check (follow-up): VALID. `mail_deliveries` gains a nullable `token_hash` (the SHA-256 digest of the
   token the mail carries, set at the intent insert) and the terminal status `skipped` (`pending`, `claimed`, `sent`,
   `skipped`, listed the same way everywhere). Before step 2 the fast path and the relay run a currency check; a token that
   is no longer current makes the row `skipped` with `payload` and `sent_at` NULL and the log line `Skipped a confirmation
e-mail whose token is no longer current`. The purge selects `skipped` rows by `created_at` without counting them, and
   the partial indexes follow. T14.2.3 (text and Verify) and T14.2.6 test a resend between the intent and the send: the old
   intent ends `skipped` and only the new mail goes out.
4. Behat and the relay: VALID. The Behat kernel runs in-process against the test database and the compose workers use the dev
   database, so the Behat reset step runs the mail relay once through the relay console command with `--once` before it
   polls MailCatcher. T14.3.3 names the option; T14.2.3 Files and Verify use it. MailCatcher is the compose `mailer`
   service (`docker-compose.override.yml`, `MAILER_DSN=smtp://mailer:1025`), up in the E2E path (`make start`, then
   `make behat`).
5. Reset status: VALID. `features/password_reset.feature` expects 204, so the "(202)" of the T14.2.3 Verify, of the T14.14
   smoke list and of the round 21 entry above is now 204.
6. Thread 4838652168 (Valkey and PostgreSQL in one transaction): VALID. The confirmation token lives in Valkey
   (`RedisTokenRepository`, 24 h TTL), so no PostgreSQL transaction covers it. US-ADR-9 step 0 now states the order per
   token kind: reset tokens and e-mail change requests are PostgreSQL tables written in the intent transaction; the
   confirmation token is saved first and the intent committed after it. A failed save writes nothing; a failed commit leaves
   an orphan token that expires and no mail; a token that vanishes later ends `skipped`.
7. Thread 4838652182 (currency check for every role): VALID. The relay picks the store from `subscriber` and `message_role`:
   the Valkey store, `password_reset_tokens` by `token_value`, `email_change_requests` by the confirmation hash
   (`confirm_new_address`) or the cancellation hash (`notice_old_address`). A superseded, used or gone token ends `skipped`.
8. Thread 4838652201 (expiry): VALID. The check also rejects an expired token by the store's own expiry (the Valkey TTL,
   `isExpired()` on `PasswordResetToken` and `EmailChangeRequest`, both verified in `src`); the `created_at` purge stays
   as a backstop.
9. Thread 4838652212 (token-free notices): VALID. The mails of `PasswordChangedEventSubscriber`,
   `EmailChangedEventSubscriber`, `PasswordResetConfirmedEventSubscriber` and the OAuth `SocialIdentityNotificationSubscriber` carry no token, so `token_hash` is NULL. They
   are never skipped or purged while unsent, they retry with backoff under the `oldest_due_age` alert, and `sent` rows keep
   the 30-day `sent_at` retention. The unsent partial index adds `AND token_hash IS NOT NULL`.
10. Thread 4838652219 (partial batch order): VALID. A buffered registration is in flight until it is saved and
    acknowledged, so it is saved and acknowledged before the two zero reads, not after the stop. T14.11.1, the T14.11.2
    Verify, the S14.11 AC and US-ADR-14 say so, and the dump still waits for the acknowledgement.
11. Threads 4838652157 and 4838652234 (token-free outbox row, who generates the token): VALID. T14.3.3 and T14.3.4 state
    that the outbox row and the envelope are built from the token-free event, so there is nothing to filter. US-ADR-9
    step 0 states that `ConfirmationTokenFactory` generates the raw token (called by `UserRegisteredEventSubscriber` and the
    two resend paths) and that it travels only in memory inside the `ConfirmationEmail` of the synchronous
    `SendConfirmationEmailCommand` to `SendConfirmationEmailCommandHandler`. `UserConfirmedEvent.tokenValue` stays a digest.
12. Thread 4837351586 (delayed count and two reads): already stated in T14.11.1, the T14.11.2 Verify, US-ADR-14 and
    US-FR-15; the S14.11 AC named only "one zero read", so it now also names two reads less than 240 s apart.
13. Thread 4838683671 (worker stopped before its in-flight jobs finish): VALID. A job that finishes after the stop can
    enqueue a delayed retry. After the worker stops and its in-flight jobs have finished or been acknowledged, the three
    counts (visible, in-flight, delayed) are read once more; if any is above zero the worker is started again, the drain
    resumes and the two reads at least 240 s apart are repeated. The dump starts only when that recheck reads zero (T14.11.1,
    T14.11.2 Verify, the AC, US-ADR-14, US-FR-15).

14. Reviewer finding, all application mail (round 21f): VALID. Architecture "Mail decision" still said token-free mail stays in
    the `user.mail.v1` consumer. All application mail, token-free notices included, now goes through `mail_deliveries` and the
    mail relay, so no application mail is on Kafka and `user.mail.v1` is not created. Changed: the mail decision, the
    transport-mapping row (`send-email` is retired, its legacy SQS queue is still drained at cutover, T14.11.1), the T14.17.1
    DLQ topic list, the T14.2.1 note on the `SendEmailMessage` handler, the open question in the product brief and the
    retry-schedule line of the earlier round. No story or task was added or removed.
15. `SocialIdentityNotificationSubscriber`: VALID. `SocialIdentityLinkedNotificationSubscriber` and
    `SocialIdentityUnlinkedNotificationSubscriber` extend it and send a mail built from translator parameters only
    (`provider`), so it joins the token-free notice list in US-ADR-9 and item 9.
16. Nit, "reset and confirmation token tables": VALID. Confirmation tokens are in Valkey, so the US-ADR-9 payload paragraph
    now says "the reset token table and the Valkey confirmation store keep only the hash".
17. Follow-up review, orphan `worker-mail`: VALID. With `send-email` retired, US-ADR-13 and T14.8.1 no longer plan a
    `worker-mail` Deployment; the workers are `worker-registrations`, `worker-events` and `worker-outbox`, which also runs
    the mail relay loop. The before/after diagram (architecture.md) now says "workers x2 + outbox relay" and US-FR-12
    (prd.md) lists batch, domain events and the outbox relay.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 22 (automated review of 949e7dc, 1 finding, and the blocking follow-up)

1. Token-free notices retry forever (thread 4839196571): VALID. A permanently rejected recipient was never given up on. The
   status enum is now `pending`, `claimed`, `sent`, `skipped`, `failed`, and a row of any kind (token-bearing or token-free)
   ends `failed` on a permanent 5xx rejection (`5.1.x` recipient or address errors) or when a release would make `attempts`
   reach `MAIL_DELIVERY_MAX_ATTEMPTS` (default 20; with the existing backoff the waits are `backoff(1)` to `backoff(19)`, at
   most `19 * cap`). A failed row has `payload` NULL, `sent_at` NULL and a new `failed_at`, logs `Gave up delivering an
e-mail` without the address or token, and increments `user_service_mail_deliveries_failed_total{subscriber,message_role,reason}`
   (`permanent_rejection`, `max_attempts` or, from item 2, `lease_expired`). A temporary 4xx keeps retrying, and token-free notices are still never skipped or
   age-purged while unsent. `failed` rows are purged by `failed_at` after the 30-day window, with a third partial index on
   `failed_at` where `status` is `failed`. Changed: US-ADR-9 (column list, token-free paragraph, step 3, relay paragraph,
   purge paragraph), US-FR-5, T14.2.3 (text, Verify, migration index), T14.2.6, the S14.2 AC, T14.4.10 (the counter) and
   T14.15.1 (an alert on any increase). No story or task was added or removed.

2. Lease takeover never counted (reviewer, blocking): VALID. The takeover only renewed the lease, so a row whose send
   crashed, ran out of memory or hung past the lease looped forever. The takeover `UPDATE` now also sets
   `attempts = attempts + 1` and adds `AND attempts + 1 < :max`; a takeover that would reach `MAIL_DELIVERY_MAX_ATTEMPTS`
   is replaced by the failed `UPDATE` with `reason` `lease_expired` (predicate `status = 'claimed' AND lease_expires_at < now()
AND attempts + 1 >= :max` in place of the lease token, the exact complement of the takeover), with the log line and the counter. A takeover counts as an attempt without a backoff, so
   the backoff-span sentence now says it adds no wait and the lease lengths come on top. Mirrored in step 1 and the
   relay rules and relay paragraph of US-ADR-9, US-FR-5, T14.2.3 (text and Verify), T14.2.6, the S14.2 AC and the
   T14.4.10 reason values.
3. Failed `UPDATE` and attempts (nit): VALID. The failed `UPDATE` also sets `attempts = attempts + 1`, so a `max_attempts` row
   stores the configured maximum; T14.2.3 Verify and T14.2.6 assert it.
4. Where the settings live (minor): `MAIL_DELIVERY_MAX_ATTEMPTS`, `MAIL_DELIVERY_BACKOFF_BASE_SECONDS` and
   `MAIL_DELIVERY_BACKOFF_CAP_SECONDS` are non-secret environment variables with defaults in `.env` and `.env.test` and the
   chart value `env` rendered into the ConfigMap of T14.7.2 (the way the bundle states its other non-secret settings),
   read as `config/services.yaml` parameters. Stated in the US-ADR-9 relay rules and in the T14.2.3 Files.

5. Fencing after `lease_expired` (reviewer, blocking): VALID. The `lease_expired` failed `UPDATE` did not rotate the lease
   token, so the stale holder's late mark or release, fenced only by `lease_token = :token`, could turn `failed` back into
   `sent` or `pending`. The `lease_expired` failed `UPDATE` now also sets `lease_token = NULL`, and the mark, the release,
   the skip and the permanent and `max_attempts` failed updates all add `AND status = 'claimed'` next to
   `lease_token = :token`. The stale holder's late mark or release then updates zero rows and records the existing
   fencing metric, as after a takeover. The failed log line and `user_service_mail_deliveries_failed_total` fire only
   when the `UPDATE` changes exactly one row, so two relays racing on one expired row give one failure and one increment.
   Mirrored in US-ADR-9 steps 1 to 3, T14.2.3 (text and Verify) and T14.2.6 (a stale late mark or release leaves the row
   `failed`; two racing relays give one increment). Nit: the exact backoff formula is for the takeover-free case, and
   `19 * cap` is the bound that always holds.
6. Complement predicate (reviewer, blocking): VALID. The `lease_expired` failed `UPDATE` also matches only
   `attempts + 1 >= :max`, the exact complement of the takeover's `attempts + 1 < :max`, so the relay runs the takeover and
   then the failure with no read in between and a row with few attempts can never end `lease_expired`. Mirrored in T14.2.3.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 23 (automated review of af4803c, 7 findings, checked against the PHP code in `src/`)

1. Resend deletes the old lookup before the commit (T14.2.3, US-ADR-9 step 0): VALID. `RedisTokenRepository::save()` deletes
   the lookup key of the user's previous token before it writes the new one, so a failed PostgreSQL commit left the earlier
   link dead. The writer now reads the previous token document before the save and restores it when the commit fails;
   a failed restore is logged and counted. T14.2.6 gains a failure-injection case (commit failure after an earlier link
   was sent: the earlier link still works). (superseded in round 24)
2. SMTP 5xx on an authentication failure (T14.2.3, US-ADR-9 step 3): VALID. Only recipient-specific rejections (550, 551,
   553 on `RCPT TO`) end a row `failed`; 535, 530, 534, other relay-wide 5xx replies, TLS, connection, configuration and
   decryption errors keep the row `pending` with its payload and `attempts` unchanged, count in
   `user_service_mail_relay_errors_total{class}` and recover after the fix. Test added to T14.2.6.
3. Reset response time (US-ADR-9 step 0, T14.2.3): VALID. A known account commits a token and an intent, an unknown one
   writes nothing. The claim no longer rests on removing SMTP: both branches answer after `PASSWORD_RESET_MIN_RESPONSE_MS`
   (above the known-account p99; the tail above it is the stated residual) and the gateway rate limit stays. The Verify
   adds a timing test (see the review of the commit below).
4. Relay in a later story (S14.2 needed S14.3): VALID. The relay console command `app:relay-mail-deliveries` and its
   `--once` option are now created in T14.2.3 (Files, text, Verify); T14.3.3 only runs it in the outbox relay worker.
   The dependency S14.3 on S14.2 is unchanged and now sufficient, no task was added, and the story sizes are unchanged
   because the command moves inside the existing repository-level extra.
5. Failed alert missed after a crash (US-ADR-9 step 3, T14.4.10, T14.15.1): VALID. The alert now reads the durable gauge
   `user_service_mail_deliveries_failed_recent` (rows `failed` inside `MAIL_DELIVERY_FAILED_ALERT_WINDOW_SECONDS`, exported on
   each relay pass); the counter stays for rates. Test: a crash after the `failed` commit still raises the alert. (superseded in round 24)
6. Superseded digest after concurrent resends (US-ADR-9 step 2, T14.2.3): VALID. `find()` requires the token found by digest
   to be the owner's current one (`findByUserId`), `findByHash` does not. The relay and the fast path now apply the same
   check and skip a superseded digest, keeping the unused and expiry checks. Test added to T14.2.6.
7. Key swap strands pending payloads (US-ADR-9 payload paragraph, T14.2.3, T14.10.5): VALID. The payload now has its own
   key `MAIL_PAYLOAD_ENCRYPTION_KEY` with a key-id prefix and an optional previous key kept until no row carries the old id
   (see the review of the commit below). The writers `RequestPasswordResetCommandHandler`,
   `SendConfirmationEmailCommandHandler` and the e-mail change are unchanged.

Review of the round 23 commit (independent review, 11 findings), all fixed in the same commit:

1. Rotation locks out 2FA users: VALID. `TwoFactorSecretEncryptor` also encrypts every user's TOTP secret
   (`SetupTwoFactorCommandHandler`) and stored secrets never drain, so a previous-key scheme on that key would lock users
   out. The mail payload has its own `MailPayloadEncryptor` and `MAIL_PAYLOAD_ENCRYPTION_KEY` (key-id prefix, optional
   previous key and id variables in `.env`, `.env.test` and the chart); the 2FA key and format are unchanged and not
   rotated without a re-encryption of user secrets (out of scope). An unprefixed payload cannot occur (new table). A relay
   start-up and readiness check fails on a row whose key id has no configured key. T14.10.5 and T14.2.6 updated.
   `EncryptPlaintextTwoFactorSecretsBackfiller::isEncrypted` only calls the 2FA encryptor and is unaffected.
2. Restore race: VALID. An unconditional restore could overwrite a newer token, and `save()` would delete the newer
   digest. Replaced by `restoreIfCurrent(ConfirmationToken $previous, string $failedDigest)`, one Lua script on the raw
   connection, with the `PTTL` of the owner key read before the save (chosen over adding an expiry field); a failed
   compare is a no-op counted as superseded. T14.2.6 asserts the restore and a newer-token-wins case. (superseded in round 24)
3. Connection failure grouping: VALID. Only a temporary 4xx keeps the plain release; connection and TLS errors are
   relay-wide.
4. SMTP classification: VALID. A `StageTaggingEsmtpTransport` subclass of `EsmtpTransport` tags the stage; terminal only for 550, 551, 553 at
   `RCPT TO` with `5.1.x` (`5.2.1`, `5.2.2` by policy); `5.7.x` at `RCPT TO` is relay-wide; DATA-stage 5xx count toward
   `max_attempts`; a breaker (`MAIL_RELAY_RCPT_REJECTION_BREAKER`, default 5) makes the rejection relay-wide (counted over a cross-pass window, see the second review). Tests added. (superseded in round 24)
5. Timing: VALID. The dummy transaction is dropped (foreign key and unique constraints); the floor stays with a concrete
   nightly test (N = 200 per branch, floor, median difference below 5 ms, KS p above 0.01).
6. Re-encrypt command and refusal: VALID. The command clause is dropped and the refusal is the start-up and readiness check.
7. Covered by 2.
8. Alerts: VALID. The alert fires on a delta of the durable gauge; the failed counter is not alerted. (superseded in round 24)
9. Compose and interim runner: VALID. T14.2.3 Files add the compose `mail-relay` service, and S14.2 is not released to a
   deployed environment before S14.3 has merged.
10. Overage: VALID. S14.2 +1 day: the repository-level overage rows and the readiness reconciliation say about 8 days.
11. AC punctuation nit: fixed.

Second review of the round 23 commit (9 findings), all fixed in the same commit:

1. Stage tagging: VALID. A decorator cannot see the SMTP stage; `StageTaggingEsmtpTransport extends EsmtpTransport`
   overrides `executeCommand`, derives the stage from the command verb and is built by a factory for the `smtp` scheme.
2. `restoreIfCurrent`: VALID. The script gets namespaced keys and marshalled values as ARGV, compares by the 64-hex digest,
   sets both keys with `PX <pttl>` and runs only when `PTTL` > 0; the previous document and `PTTL` are read together. The
   double-failure residual is stated. (superseded in round 24)
3. Alert: VALID. The alert reads `changes()` of `user_service_mail_deliveries_last_failed_timestamp_seconds`;
   `failed_recent` is for dashboards. (superseded in round 24)
4. Fast path: VALID. A `RCPT TO` rejection on the fast path is released without `attempts + 1`; T14.2.6 has the case.
5. Checksum sentence: restored.
6. Runner: the chart runs the relay command in the existing worker Deployment from S14.2 on; T14.3.3 reuses it.
7. Commit body: replaced the stale lines.
8. Totals row: now about 8 days.
9. Breaker: counted over a cross-pass window (`MAIL_RELAY_RCPT_REJECTION_WINDOW_SECONDS`, default 600) from the new
   `failed_reason` and `failed_at`.

Third review of the round 23 commit (5 findings), all fixed in the same commit:

1. `failed_reason` written nowhere: VALID. The column list, the failed `UPDATE` (and the `lease_expired` variant of step 1)
   and the T14.2.3 migration (nullable column with a CHECK on the three reasons) now carry it; the breaker count uses the
   existing `failed_at` partial index. (superseded in round 24)
2. Relay runner: option (a) picked, because option (b) would pull S14.8, and with it S14.7, into S14.2 and move its wave.
   T14.2.3 creates `deploy/chart/templates/workers.yaml` with the `worker-outbox` Deployment and its `mail-relay`
   container; T14.8.1 extends it and S14.3 shares it. (the `workers.yaml` part superseded in round 24) Legacy platform: the workflows only build images
   (`publish-poc-images.yml`, "Build explicit production web and worker targets"; no deploy job), and the worker image
   starts its processes from `infrastructure/supervisor/supervisord.conf`, so T14.2.3 adds a `mail-relay` program there.
   US-ADR-13, T14.8.1, T14.3.3 and PRD line 85 match. One repo-level dependency added (see the fourth review); no wave or critical-path figure changed.
3. Breaker: the count includes the rows the pass ended; it stays open until a later `RCPT TO` is accepted, every rejection
   is released as `rcpt_breaker` meanwhile, at most 4 rows fail per incident; the state is in `mail_relay_state`
   (`rcpt_breaker_opened_at`, `last_rcpt_accepted_at`). T14.2.6 has the stays-open case.
4. Typos in T14.2.3: fixed.
5. Alert: `user_service_mail_deliveries_last_failed_timestamp_seconds > time() - 600` everywhere. (superseded in round 24)

Fourth review of the round 23 commit (2 material and 3 other findings), all fixed in the same commit:

1. `mail_relay_state`: VALID. The migration inserts the single row (`id = 1`, `CHECK (id = 1)`, both timestamps NULL); the
   breaker is open while `rcpt_breaker_opened_at IS NOT NULL AND rcpt_breaker_opened_at > COALESCE(last_rcpt_accepted_at,
'-infinity')`; both timestamps are database event times written with `GREATEST`. The guarantee is reworded to at most
   N - 1 rows per window while `RCPT TO` acceptances continue elsewhere, and the partial relay-wide cause (one provider
   blocklisting one domain) is an accepted residual with the failed-delivery alert and a per-domain panel as mitigation.
   T14.2.6 matches.
2. T14.8.1 and T14.2.3 are symmetric: each creates `workers.yaml` if absent or extends the other's, so neither depends on
   the other's merge order. (reversed in round 24)
3. S14.7 is added before the chart parts of S14.2 (Depends line, repo-level extra dependencies, architecture edge list).
   Checked: S14.7 is in wave 3 and S14.2 in wave 4, so no wave moves, and S14.7 is off the 31-day critical path and
   the second chain; no wave or critical-path figure changed.
4. Missing comma and the S14.2 `SchemaTest` list (`mail_relay_state`): fixed.
5. `infrastructure/supervisor/worker-healthcheck` gains the `mail-relay` program with `numprocs = 1`; both supervisor
   files are in the T14.2.3 Files.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 24 (automated review of b181268, 7 findings on the mail relay and the schedule)

1. Earlier link lost on a failed resend (two review threads): VALID. The restore mechanism had two gaps: two concurrent
   resends that both fail made one restore the other's never-mailed token, and a Valkey error during the restore lost
   the earlier link. Replaced by retain until replaced: a resend writes the new digest key and owner key and keeps the
   previous digest key; a link is valid when its token is unused, unexpired and either owner-current or the token on the
   latest committed confirmation intent of the user in `mail_deliveries` (new `user_id` column and the `confirmation_intent_heads` table, see pass 3) (the owner-current clause is superseded in round 28); the writer deletes the superseded digest key after the commit, best effort. `restoreIfCurrent`,
   the `PTTL` read, the Lua script, the double-failure residual and the two restore metrics are removed (US-ADR-9 step 0
   and step 2, T14.2.3, T14.2.6, T14.4.10, T14.15.1). Tests: a failed commit, two concurrent failed commits and a Valkey
   error keep the mailed link working, and a successful resend rejects the older link. Confirming a link whose token is not
   owner-current costs one indexed PostgreSQL read (superseded in round 28).
2. Failed-delivery alert window: VALID. The alert on `last_failed_timestamp_seconds > time() - 600` could expire before
   anyone looked, and the window variable had no owner. Replaced by a durable alert: the nullable column
   `mail_deliveries.acknowledged_at`, the gauge `user_service_mail_deliveries_failed_unacknowledged` (rows `failed` with
   `acknowledged_at IS NULL`, exported on each relay pass), the alert while it is above 0, the console command
   `app:acknowledge-mail-failures` (optional `--event-id`, in the runbook of T14.15.3), and a purge that never deletes an
   unacknowledged `failed` row. The gauges `last_failed_timestamp_seconds` and `failed_recent` and
   `MAIL_DELIVERY_FAILED_ALERT_WINDOW_SECONDS` are removed. T14.2.6 asserts that a crash after the `failed` commit and
   before the counter increment, also after a relay outage longer than any window, still raises the alert and that
   acknowledging clears it. The older entries of round 23 that describe the old alert are marked as superseded.
3. `worker-outbox` owner: VALID. One owner: T14.2.3 creates the `worker-outbox` Deployment and its `mail-relay` container
   (needed before the S14.2 gate) in the separate file `deploy/chart/templates/worker-outbox.yaml`; S14.3 runs the outbox
   relay in it; T14.8.1 creates `workers.yaml` for `worker-registrations` and `worker-events` only. This reverses the
   fourth-review entry above, which had both stories create or extend one `workers.yaml`: separate files remove the
   merge-order dependency without a new edge. US-ADR-13, T14.2.3, T14.3.3, T14.8.1 and the note under the S14.8 table say
   the same.
4. S14.2 wave: VALID. The header now says P3 wave 4, matching the wave table, and states that S14.7 sits in wave 3, before
   S14.2 in wave 4.
5. RCPT TO tests: VALID. T14.2.6 adds `550 5.2.1` and `550 5.2.2` at `RCPT TO` (both end `failed` with
   `permanent_rejection`) and names the 535 at AUTH as retryable.
6. 552 at DATA: VALID. A 5xx not tied to one recipient is relay-wide with no `attempts + 1`, so the old test could loop.
   A 5xx reply to `DATA` or to the end-of-data dot with enhanced status `5.2.3`, `5.3.4` or `5.6.x` is now a per-message permanent
   rejection: the row ends `failed` with the new `failed_reason` `message_rejected` (added to the CHECK and to the `reason`
   label values) and the breaker does not count it; other 5xx at DATA stay relay-wide. T14.2.6 asserts a `552 5.3.4` and a
   `552 5.2.3` at end-of-data and a `554 5.7.1` at DATA.
7. Breaker atomicity: VALID. Counting the failures of the window and committing the next one were not atomic across relay
   pods. The relay now classifies a recipient rejection in one transaction that first takes `SELECT ... FROM
mail_relay_state WHERE id = 1 FOR UPDATE`, then counts, then commits the `failed` `UPDATE` or trips the breaker. T14.2.6
   asserts that two pods rejecting concurrently never fail more than `MAIL_RELAY_RCPT_REJECTION_BREAKER - 1` rows per window.

Pass 2 of round 24 (independent review of the first pass, all findings applied):

1. Latest intent per user (the advisory lock was replaced in pass 3): the confirmation intent transaction took a per-user lock first; the
   table gains an identity `id`, `user_id` is `varchar(255) NULL`, and the latest intent is the maximum `id` (not
   `created_at`) for the user, the confirmation handler and the role `default`. The superseded key is the `token_hash` of the
   intent that was latest before this one, read under the lock; the writer deletes it after the commit and never deletes the
   digest of the owner-current token or of the latest intent (superseded in round 28). A test covers P mailed, R1 and R2 committing out of save
   order and R3 failing. The Valkey-error test is now the post-commit delete (the old key stays, the old link is rejected),
   and the two-concurrent-resends test is restated under the per-user order. `RedisTokenRepository` and the new
   `ConfirmationTokenCurrencyValidator` (application `Validator` directory) are in the T14.2.3 Files; the repository does not
   read PostgreSQL. Section 3 of the architecture notes the `user_id` column.
2. Chart ownership: the `worker-outbox` Deployment moves to its own file (see item 3 above).
3. Waves: the S14.3 header says P3 wave 5 and the S14.5 header says P3 wave 6, as in the wave table.
4. `message_rejected` also covers `5.2.3` (a `552 5.2.3` test at end-of-data); a relay-wide 5xx at DATA increments `user_service_mail_relay_errors_total` with
   `class` `config`; the residual that a deterministic per-message 5xx outside the list (for example `554 5.7.1`) retries
   until a person intervenes is stated.
5. Breaker: no transaction locks a delivery row before `mail_relay_state`; the classification runs at READ COMMITTED; no SMTP
   I/O is done under the lock; the release to `rcpt_breaker` after a trip runs in the same transaction.
6. Alert: a partial index on `failed_at` where `status = 'failed' AND acknowledged_at IS NULL` serves the count (five partial
   indexes in all); the gauge has a `reason` label; the alert is `severity: ticket` for `permanent_rejection` and
   `message_rejected` and pages for `max_attempts` and `lease_expired` (T14.15.1, T14.15.3). The purge parentheticals are merged.
7. T14.2.6 names `5.2.1` and `5.2.2` by policy in the token-free notice rule, and the older round 23 entries that the
   changes replace are marked as superseded.

Pass 3 of round 24 (re-review of pass 2, all findings applied):

1. Advisory lock: the bundle forbids advisory locks behind the Pooler (US-ADR-7, T33.9.1, the PgBouncer requirement), so
   `pg_advisory_xact_lock` is gone. The latest committed intent is a head row in the new table
   `confirmation_intent_heads` (`user_id varchar(255) PRIMARY KEY`, `latest_intent_id`, `token_hash`), created in the T14.2.3
   migration. The writer reads the old head `FOR UPDATE` first (absent on a first registration), inserts the intent, then
   upserts the head; the old head's `token_hash` is the superseded key deleted after the commit. The currency rule reads
   the head by primary key. The `(user_id, id)` index is dropped (four partial indexes plus the head table (superseded in round 28): five). The writer
   locks the head before a delivery row and the relay only reads the head, by primary key, without a lock.
2. `worker-outbox.yaml` is specified in T14.2.3: fixed replicas, a grace period longer than one relay pass plus the lease,
   `preStop`, resources, a heartbeat-file exec liveness probe touched by the relay loop each pass, a helm-unittest in the
   Verify, and the `worker heartbeat stale` alert of T14.15.1 covers it.
3. Port: `ConfirmationIntentHeadRepositoryInterface` (`findLatestConfirmationTokenHash(string $userId): ?string`, plus the
   locking read and the upsert) in the User Domain and a DBAL implementation in Infrastructure; the validator depends on
   the interface. Both are in the T14.2.3 Files.
4. The identity `id` of `mail_deliveries` is database assigned: inserts omit it (a plain DBAL insert, or an ORM mapping
   with `insertable: false` and `generated: INSERT`).
5. The older round 23 entry on the shared `workers.yaml` is marked superseded, and the `552 5.2.3` test is named in the
   round 24 entry.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 25 (automated review of e448c18, 4 findings and the carried nits)

1. Open breaker could retry forever: VALID. A release to `rcpt_breaker` now adds `attempts + 1`, so a row that keeps meeting
   an open breaker ends `failed` with `max_attempts` at the cap (the paging alert) (superseded in round 26). The other relay-wide releases (`auth`,
   `config`, `connection`, `decrypt`) consume no attempt, as before, and wait for a fix under the errors counter alert.
   T14.2.6 gains a case: breaker open, no `RCPT TO` ever accepted, the row reaches `failed` with `max_attempts` (superseded in round 26).
2. `mail_deliveries.user_id` NULL and unindexed: VALID. The column is `NOT NULL`, written for every kind (confirmation,
   password reset, e-mail change, security notices; no kind lacks a user), with a plain btree index as the per-user key and
   the lookup for erasure and export. The wording that it orders the intents is removed (architecture section 3 and
   US-ADR-9, T14.2.3 text and migration). The tenant-key note lists `confirmation_intent_heads` (primary key `user_id`, one
   row per user, never purged, removed with the user on erasure). The index count is four partial indexes plus the
   `user_id` index (superseded in round 28: five partial indexes).
3. `--event-id` matched every role: VALID. `--event-id` acknowledges every unacknowledged `failed` row of the event (all
   message roles) and `--message-role` narrows it (see pass 2 of round 25); mirrored in US-ADR-9, T14.2.3, T14.2.6, T14.15.1 and T14.15.3.
4. Round 24 wording: the entry now says "the `confirmation_intent_heads` table" instead of a partial index on a head table.
5. Carried nits: the relay only reads the head, by primary key, without a lock; the no-head race is documented and has a
   T14.2.6 case (the later commit wins the head, the earlier link stays valid only while owner-current) (superseded in round 28);
   `latest_intent_id` has no foreign key to `mail_deliveries`; each relay pass refreshes
   `user_service_worker_heartbeat_age_seconds`, so the heartbeat-stale alert covers `worker-outbox`; the third-review entry
   on the shared `workers.yaml` is marked as superseded for that part.

Pass 2 of round 25 (independent review of the first pass, all findings applied):

1. Breaker wording: the sentences that said a relay-wide failure never ends a row `failed` or clears its payload now make
   `rcpt_breaker` the exception (at the cap it ends `failed` with `max_attempts` and clears the payload) (superseded in round 26); every cap of
   "at most `MAIL_RELAY_RCPT_REJECTION_BREAKER - 1` rows per window" and its T14.2.6 assertions say "rows that fail with
   `permanent_rejection`"; US-ADR-9 states the residual that during an open breaker a mail gives up after about
   `MAIL_DELIVERY_MAX_ATTEMPTS` passes, with the `max_attempts` page as the safety net.
2. Cutover residual: confirmation tokens mailed before S14.2 have no head row, so a failed resend commit can invalidate such
   a link; the window is the 24 h TTL around the cutover and the user can resend. Stated in US-ADR-9 and T14.2.3 (superseded in round 28).
3. Erasure: the new `UserDeletedMailRecordsSubscriber` (User `EventSubscriber`, next to `UserDeletedCacheInvalidationSubscriber`;
   `DeleteUserCommandHandler` already records `UserDeletedEvent`) deletes the user's `confirmation_intent_heads` row and
   `mail_deliveries` rows by `user_id`; it is in the T14.2.3 Files and has a T14.2.6 case. Export stays "the key a later
   export would use".
4. Step 0 of US-ADR-9 lists `user_id` among the columns written at the intent insert.
5. `--message-role` requires `--event-id` and matches the rows of that event and role, one per subscriber; US-ADR-9, T14.2.3,
   T14.2.6, T14.15.1 and T14.15.3 match, and `--message-role` alone is rejected.
6. US-ADR-9 names T14.15.3 as the runbook task of the acknowledge command.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Round 26 (carried review items and the hosting alignment of org plan 1.3)

Carried items:

1. Mail to a deleted user: the relay and the fast path read the user by primary key for every row, token-free notices
   included; a missing user is not current and the row ends `skipped`. The residual is stated: a row already `claimed`
   and mid-send still goes out.
2. Orphan head row: the primary mechanism is that every intent writer reads the user row `FOR SHARE` (superseded by pass 2 item 4: `FOR KEY SHARE`) in its transaction
   and skips a user that no longer exists, so a later delete waits for the writer and the subscriber sees its rows. The
   cleanup command also deletes head rows whose user is gone, as a safety net only. The lock order is user row, head
   row, delivery row.
3. Erasure and unacknowledged failures: `UserDeletedMailRecordsSubscriber` does not delete an unacknowledged `failed`
   row; it clears its payload and other personal data and keeps it until acknowledged, then the purge removes it. The
   rule is scoped to the purge and the erasure in US-ADR-9 and T14.2.3.
4. The subscriber's deletes do not touch `user_service_mail_deliveries_purged_total` (stated once, in US-ADR-9).
5. Ports: `ConfirmationIntentHeadRepositoryInterface` gains `deleteByUserId(string $userId): void` and `deleteOrphaned(): int`;
   the new `MailDeliveryRepositoryInterface` has `deleteByUserId` and `clearPayloadsOfUnacknowledgedFailedByUserId`, with a
   DBAL implementation. The subscriber depends only on ports. T14.2.6 gains the cases.

Hosting alignment (org plan version 1.3, issue #307, section 10.6 of its migration strategy): one HA k3s cluster on
three Contabo Cloud VPS 8 nodes in the EU, namespaces `user-service` and `user-service-test`, a rehearsal node in a second
region, Cloudflare Tunnel as the only public entry, cert-manager with DNS-01, `local-path` storage on NVMe, CloudNativePG
with backups to Cloudflare R2 and a weekly restore drill, Kafka with replication factor 3 and no backup, Valkey with
Sentinel, and only SES, the state bucket and its key, Budgets, EventBridge, CloudTrail and Access Analyzer left on AWS.

1. Architecture section 1: the diagram column is marked legacy (AWS), the target path runs through the tunnel, and a new
   hosting paragraph states the decision. The avatar store is an S3-compatible endpoint, Cloudflare R2 on the target
   (OQ-8 still decides the client library).
2. US-ADR-11: the SES SMTP credentials are a SealedSecret per namespace; the egress rule allows 587 only to the SES SMTP
   endpoint for the sending pods. T14.13.3 names the SES endpoint and R2.
3. US-ADR-17 and T14.18.2: the client address is the one the gateway forwards from `CF-Connecting-IP`; a NetworkPolicy
   ingress lets only the gateway reach the service, and a caller-supplied `X-Forwarded-For` is never used. T14.7.2 holds the
   ingress rule.
4. US-ADR-13 and T14.7.2, T14.7.12: resources are sized for the shared nodes (8 vCPU and 24 GB each), the namespaces are
   named, and the chart names no storage class (`local-path` on NVMe is the platform's).
5. US-ADR-18 and T14.16.3: a Sentinel-aware Valkey DSN. US-ADR-19 and T14.3.5: replication factor 3, minimum ISR 2,
   `acks=all`, no Kafka backup. T14.3.1: the arm64 note is replaced (images stay multi-arch).
6. Backups and the E33 cutover: the point-in-time restore comes from the pgBackRest backups in R2, with CloudNativePG
   on-demand backups at the freeze and after the import verify (architecture section 5, T14.11.1); T14.13.6 records the
   restore on the rehearsal node.
7. The availability wording that assumed one zone (US-R12, the risk row, the quality view, US-P-11, US-P-12, US-P-14 and
   US-P-15 rows) now describes the three-node cluster and the rehearsal node; P-D7 is settled in favour of HA.
8. implementation-readiness.md gains the finding PA-9.

Counts after this round: 35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B (unchanged).

### Pass 2 of round 26 (review of 83fc11e, with the automated review comments on 9c93634)

Citations of the platform plan refer to its `migration-strategy.md`.

1. SMTP egress (section 3.5): the k3s network policy controller supports only CIDR, selector and port rules, and the SES
   addresses are unstable, so US-ADR-11 adopts egress class 3 (`0.0.0.0/0` minus RFC1918, link-local and the node IPs, on
   443 and 587, enabled by the label `vilna.io/egress=external`). The web pods and the outbox relay worker carry the
   label. The residual is stated: any labelled pod can reach 587, but only the relay worker mounts the SES SMTP
   SealedSecret. An FQDN-capable CNI is a future org decision. T14.13.3 asserts 587 from the relay pod and the denial of
   an RFC1918 and a link-local probe. "SES only" and "no other pod can reach 587" are gone.
2. Kafka (section 3.9): replication factor and minimum ISR are per environment and come from values (prod 3 and 2 on
   three brokers, test 1 and 1 on one broker); the architecture hosting paragraph, US-ADR-19 and T14.3.5 say so.
3. Client address (section 3.6): the edge overwrites the header from `CF-Connecting-IP`, the gateway strips client-address
   headers and writes `X-Forwarded-For` (from its own client address, superseded in round 28: from the edge-set header), the service reads that header, `TRUSTED_PROXIES` holds the pod CIDR, and the
   NetworkPolicy admits the web pods only from `api-gateway`, plus the `observability` scrape and the service's own
   verify and smoke Jobs. US-ADR-17, T14.7.2 and T14.18.2 use "never from one a caller supplies".
4. The writer's user-row read is `FOR KEY SHARE`, which conflicts only with `DELETE` and key updates, so ordinary user
   updates are not blocked (US-ADR-9, T14.2.3, T14.2.6). The lock order is unchanged.
5. A failed row already has `payload = NULL`, so the method `clearPayloadsOfUnacknowledgedFailedByUserId` is dropped and
   `MailDeliveryRepositoryInterface::deleteByUserId` is renamed `deleteByUserIdExceptUnacknowledgedFailures`; item D
   below adds one narrower clear method.
6. OQ-8 is closed by the org v1.3 rule for user-service (keep the AWS SDK out of the service): the avatar store uses
   `async-aws/s3`, which requires only `php`, a few `ext-*` and `async-aws/core` (checked on Packagist), so it does not
   depend on `aws/aws-sdk-php`. T14.5.1 removes the SDK and ports `S3ClientFactory` and `S3AvatarStorage`; T14.5.5 removes
   the `Aws` layer and adds an `AsyncAws` layer narrowed to the avatar-store paths; the T14.5.6 gate has no exception and
   its patterns are anchored so that `async-aws/*` does not match. PRD, brief, readiness (C3, C5, PA-9) follow. (superseded in round 27)
7. T14.16.3 and US-ADR-18: the Valkey DSN is Sentinel-aware in prod (a replica and three Sentinels) and a plain DSN on
   a single instance in test.
8. Brief US-R12 now reads "P-D7 settled in favour of HA".

Automated review comments:

- A (review body, epics T14.2.3 and T14.2.6): the owner key is written only after the intent transaction commits (best
  effort, the head covers a failed write); the digest key is written before and must succeed. A failed commit never
  touches the owner key. Residual: a save that commits later supersedes (save A, save B, commit and mail B, commit A) (the owner-key fallback is superseded in round 28: the head is authoritative).
- B (4896950454): the writer checks the digest write result and aborts the transaction otherwise (`saveDigest()`);
  `saveOwner()` runs after the commit. Named in T14.2.3 (resend only; registration included from round 31, superseded in round 31).
- C (4896950451): the user-row rule covers the token-free notice writers and the redrive path; T14.2.6 gains a case.
- D (4896950461): an `rcpt_breaker` release at the attempt cap ends `failed` with the new reason
  `rcpt_breaker_exhausted`, keeps its encrypted payload and pages; `app:acknowledge-mail-failures --requeue` (with
  `--event-id`, optionally `--message-role`) resets it to `pending` with `attempts = 0`; a plain acknowledgement clears
  the payload and the purge clears it as usual. The gauge reasons, the paging alert, the CHECK, the erasure text and
  the tests follow. This reverses the drop of item 5: `clearPayloadsOfUnacknowledgedRcptBreakerExhaustedByUserId` clears
  the kept payload of such rows on erasure.
- E (4896950448): the mail payload key rotates in two rolls (new key as previous, then the switch of the current key).
- F (4896950463): S14.8 gains the dependency on S14.2 for T14.8.4, so the supervisor files that T14.2.3 edits are
  removed after it; both merge orders stay valid.
- G (4896950470) and H (4896950467): the PRD delivery requirement lists `message_rejected` at `DATA`, and the 30-day
  purge applies to acknowledged failed rows only.

### Pass 3 of round 26 (review of 925df0e)

1. Fast-path SMTP egress: `worker-registrations` and `worker-events` send right after the commit (US-ADR-9), so both carry
   `vilna.io/egress=external` and mount the SES SMTP SealedSecret (`MAILER_DSN`), as `worker-outbox` does. The web pods
   never mount it. US-ADR-11 states the residual for the three workers; T14.13.3 and its Verify line assert 587 from the
   two message workers and the relay pod, and the RFC1918 and link-local denial still holds.
2. The new entries no longer name the review tool; they say "automated review".
3. Raw-token bound (US-NFR-11): the exception is limited to the encrypted column, cleared at the mark, purged by
   `created_at`, or kept on an unacknowledged `rcpt_breaker_exhausted` row until the acknowledgement clears it. A token in
   such a row has long expired, so `--requeue` ends a token-mail row `skipped` by the currency check. Such a row blocks
   the key-rotation drain until it is acknowledged or requeued, and the runbook handles those rows first. (superseded in round 27)
4. A failed `saveOwner()` after a successful resend leaves the previous token valid beside the new head until its 24 h
   TTL (superseded in round 28: the head is authoritative, so the previous link is rejected). The residual is stated in US-ADR-9, counted by `user_service_confirmation_owner_write_failures_total`, and
   T14.2.6 asserts "older link rejected" only when the owner write succeeds, with a test for the failed-write case (superseded in round 28).
5. The breaker-row statements of rounds 25 and 25 pass 2 are marked "(superseded in round 26)".
6. The PRD terminal-failure list names all five reasons and points to US-ADR-9.
7. OQ-8: `async-aws/s3` is an S3-protocol client used against R2 with no AWS credentials. The org v1.3 row "keep the AWS
   SDK out" is read as excluding `aws/aws-sdk-php`; the reading is reported to the org, and OQ-8 is closed pending that
   confirmation. The anchored `no-aws-check` patterns let `async-aws` through on purpose. PRD, T14.5.1, T14.5.6, C5 and
   PA-9 say so. (superseded in round 27)

### Pass 4 of round 26 (automated review of a1425db)

1. T14.2.3: the breaker cap now ends a row `failed` with `rcpt_breaker_exhausted`, not `max_attempts`, matching the exception stated below it.
2. US-ADR-9 residual (architecture.md): the safety net during an open breaker is the paging `rcpt_breaker_exhausted` alert.
3. US-NFR-11 (prd.md): the raw-token exception also names an unacknowledged `rcpt_breaker_exhausted` row, kept until the acknowledgement clears it, as in US-FR-5. (superseded in round 27)

### Round 27 (automated review of a1425db)

Each finding was checked against the text before the fix.

1. Avatar store credentials: `async-aws/s3` removes the AWS SDK and the IAM credentials, but R2 still needs an S3 API
   access key id and secret. The wording "no AWS credentials" became "no AWS IAM credentials" in T14.5.1, T14.5.6, the
   PRD, readiness C5 and the product brief. T14.7.2 adds the avatar settings of the web pods only (the R2 account
   endpoint in an endpoint env, one bucket per namespace, and a per-namespace SealedSecret with the access key id and
   secret); T14.7.8 and US-ADR-11 name the secret.
2. Raw-token bound: an `rcpt_breaker_exhausted` row could keep a live token, because the backoff cap is shorter than
   the token lifetime and unacknowledged failed rows are never purged. The purge of T14.2.3 now also sets `payload` to
   NULL on such a token-mail row once `created_at` is older than the longest token lifetime, and the row stays for the
   gauge and the alert. `--requeue` refuses a row whose payload is NULL (the operator acknowledges it instead); a
   token-free notice stays requeueable. US-NFR-11, the PRD, the key-rotation drain note, T14.2.6 and T14.15.3 say so,
   and the claim that the token "has long expired" is removed.
3. A token-free notice is never skipped except when the user no longer exists (US-ADR-9, T14.2.3, the PRD).
4. `source_ip`: the verify and smoke Jobs do reach the auth routes with synthetic accounts, and `TRUSTED_PROXIES` covers
   the pod CIDR. The claim "never reach the auth routes" is removed and an accepted residual is stated; callers outside
   the namespace other than the gateway stay blocked.
5. Architecture section 1 now states the egress class 3 rule, names the labelled pods (the web pods and the three
   mail-sending workers) and the residual that kube-router has no FQDN rules.
6. Round 26 item 2 is marked "(superseded by pass 2 item 4: `FOR KEY SHARE`)".
7. C5 and OQ-8 stay open pending org confirmation; the readiness row, the PRD, the brief and PA-9 agree.

### Round 28 (automated review of 4891ebf)

Each finding was checked against the text before the fix. All four were valid.

1. Late owner write: a delayed `saveOwner()` of an older commit could revive a superseded link beside a newer head. The
   committed head is now authoritative whenever a head exists, in the currency check of the confirmation lookup, the fast
   path and the relay; the owner-key fallback applies only to a user with no head row (a token mailed before S14.2).
   `saveOwner()` is conditional on the head still naming its token. The residual texts, the cleanup rule (never the digest
   of the new head) and the `user_service_confirmation_owner_write_failures_total` wording follow. T14.2.6 gains the
   interleaving (A commits, B commits and writes its owner key, the delayed owner write of A lands, the delete of the
   digest key of A fails): B stays current, A is neither accepted nor relayed.
2. Client address: the gateway migration plan (GW-FR-10) and the platform plan (section 3.6) say the gateway strips any
   client-supplied `X-Forwarded-For` and writes it from the edge-set header (`GATEWAY_CLIENT_ADDRESS_HEADER`, trusted only
   from `GATEWAY_PROXY_TRUSTED_CIDRS`), never from its own peer address, which is the edge. US-ADR-17 now says so and
   cites both rules; the T14.18.2 Verify line adds a full-chain test with two distinct external addresses that stay
   distinct in the audit `source_ip` and in the sign-in limiter keys. (The "never from its own peer address" clause is superseded by the round 28 follow-up: counted peer-address fallback.)
3. Outbox replay: published `outbox_messages` rows are kept for `OUTBOX_PUBLISHED_RETENTION_DAYS` (default 14, the
   recovery window of the 14-day dead-letter retention) and purged by a fourth cleanup command,
   `app:cleanup-published-outbox` (T33.7.2 now runs four; superseded in round 29). The new command `app:replay-outbox --from --to` republishes
   the rows of a `published_at` window with the original `event_id`, `event_type` and key, leaving `published_at`
   unchanged; consumers deduplicate. The text is in T14.3.3 (with tests), the DR paragraph of US-ADR-19, the PRD recovery
   record and T14.13.6. No id was added, so the counts are unchanged.
4. Purge index: a partial index on `created_at` where `status = 'failed' AND failed_reason = 'rcpt_breaker_exhausted' AND
acknowledged_at IS NULL AND payload IS NOT NULL AND token_hash IS NOT NULL` serves the payload clear of the purge
   (the column is `failed_reason`). The table now has five partial indexes, plus the `user_id` index; T14.2.3 asserts
   them from `pg_indexes`.

Counts after this round: unchanged (35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

Round 28 follow-up (independent review):

1. US-ADR-17 and T14.18.2 no longer say the gateway never uses its peer address. It falls back to it only when the
   edge-set header is missing, empty, a list, malformed or from an untrusted peer, and the gateway rule counts every
   fallback. On the edge path the peer is the edge pod, so clients that hit the fallback share one address; this is an
   accepted residual for the audit `source_ip` and the sign-in limiter, visible because the case is counted.
2. Older entries whose rule statements the round reversed are marked "(superseded in round 28)": the owner-current
   validity rule, the cost of confirming a non-owner-current link, the cleanup of the owner-current digest, the count of
   four partial indexes, the pre-S14.2 residual and the failed-owner-write test.
3. The sentence that commits out of save order never invalidate a mailed link now says that the link on the latest
   committed intent always stays valid, with the stated save A, save B, commit and mail B, commit A residual excepted.

### Round 29 (automated review of 15bdbb4)

Each finding was checked against the text before the fix.

1. Delayed owner write after a user delete: the head check of `saveOwner()` is not atomic with the delete of the head and
   the owner key, so the write can recreate an owner key for a deleted user. The finding is not a hole, so no fence
   (generation, tombstone or cutoff) is added: no consumer accepts a token without its user. The relay and the fast path
   read the user row by primary key and end the row `skipped` for a missing user, and `ConfirmUserCommandHandler` loads
   the user through `GetUserQueryHandler`, which fails with not found for a deleted user; user ids are not reused. The
   stray key is inert and expires with its 24 h TTL. US-ADR-9 and T14.2.3 state this, and T14.2.6 gains the interleaving
   (the subscriber deletes the head, the delayed write recreates the owner key, nothing validates).
2. T33.7.2 and the outbox purge: S33.7 does not depend on S14.3, so T33.7.2 now runs the three cleanup commands (superseded in round 30) that
   exist when S33.7 ships (T33.7.1, T33.7.4, the T14.2.3 mail purge) and T14.3.3 adds the fourth, the outbox purge, to the
   cleanup values once S14.3 has shipped. S14.3 gains the repo dependency on S33.7 (header and the list of effective
   waves). S33.7 is wave 4 and S14.3 wave 5, so no wave moves and the schedule and the critical path are unchanged.
   The earlier round 28 statement that T33.7.2 runs four commands is superseded in round 29.
3. A follow-up on the round 28 head finding asked T14.2.6 to require, not allow, the case in which A reads its head
   before B commits and its delayed owner write succeeds after B's: B's delete of A's digest fails, B stays current and A
   is rejected. T14.2.6 now names both cases, the stale skip and the late successful write. US-ADR-9 step 0 no longer
   claims that the head check stops a delayed write from rewriting the owner key: it narrows that window, and the head
   rule makes such a key harmless; T14.2.3 and the owner-write sentence of US-ADR-9 also name the late write.

Counts after this round: unchanged (35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 30 (automated review of deb520d)

The finding was checked against the text before the fix.

1. T33.7.2 ran the T14.2.3 mail purge, but S33.7 had no dependency on S14.2 and both stories sit in wave 4. The finding is
   valid: S14.2 depends on S13.3, S33.3 and S14.7, S33.7 depends on S33.3 and S21.6, and nothing orders S14.2 before S33.7.
   Adding S14.2 to S33.7, or S33.7 to S14.2, would move a story to wave 5 (and S14.3 to wave 6 in the first case), so the
   fix follows the outbox purge of round 29. T33.7.2 runs only the two commands S33.7 owns (T33.7.1 and T33.7.4). T14.2.3
   creates `app:cleanup-stale-mail-deliveries` and adds no CronJob entry. T14.3.3, in S14.3 (wave 5, which already depends
   on S14.2 and S33.7), adds the mail purge and the outbox purge entries to the cleanup values. The S33.7 and S14.3
   headers and the list of effective waves say so; S14.2 gains no dependency, so its header is unchanged. The mail purge is a backstop, so it runs once S14.3 has shipped.
   The round 29 statement that T33.7.2 runs three commands, the mail purge among them, is superseded in round 30.
2. No wave and no dependency edge changes, so the waves, the schedule and the critical path are unchanged.

Counts after this round: unchanged (35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 31 (automated review of 6be6b67)

Each finding was checked against the text and the repository code before the fix.

1. Resend throttle after a failed owner write (4897618957): VALID. `ResendEmailProcessor::process()` reads the previous token
   with `findByUserId()` (the owner key) and `ConfirmationTokenFactory::rotate()` copies its `timesSent` and
   `allowedToSendAfter`. After a committed resend B whose `saveOwner()` failed, the owner key still holds the older token, so a
   later resend copies the older cooldown and can pass before B's ends. US-ADR-9, T14.2.3 and T14.2.6 now read the throttle
   state from the committed head: `findByHash` on the head hash, with a fallback to `findByUserId` only with no head row or an
   expired head digest. A test covers a failed `saveOwner()` followed by a second resend.
2. Delayed registration save against a resend (4897618966): VALID. The registration path is `UserRegisteredEventSubscriber`,
   which runs after the user row commits, through the outbox, retries and redrive, and the resend needs only the user row
   (its id is in the registration response), so the two can overlap. `RedisTokenRepository::save()` calls
   `deleteSupersededTokenValue()`, which deletes the owner's digest key. Registration now uses the same digest-first,
   post-commit owner protocol as a resend (`saveDigest()`, `saveOwner()`, no superseded delete). The earlier text that
   scoped this protocol to a resend is superseded in round 31. T14.2.6 gains the case: resend B commits
   and mails, then registration A fails its commit, and B's link, digest key and head stay valid.
3. Stale `EmailChangeRequestedEvent` (4897618972): VALID. `EmailChangeRequestedEventSubscriber::__invoke()` runs
   `deleteByUserId` and `save` with no ordering check, so a redriven or replayed older event replaces a newer request. The
   rule is a per-user sequence (a timestamp rule was rejected, because `occurredOn` has a resolution of one
   second, so two requests of one second cannot be ordered): `users.email_change_seq bigint NOT NULL DEFAULT 0` is
   incremented under the user-row write lock (of T14.3.3), the event carries it as `sequence`, and `email_change_requests.request_seq`
   (nullable, NULL counts as older) stores it (the stored `request_seq` is superseded in round 32: the rule compares with `users.email_change_seq`). The writer skips an event whose `sequence` is at most the stored
   `request_seq`, or whose `oldEmail` is no longer `users.email`. The columns come from T33.3.3 and T33.3.4, so T14.2.3
   adds no ALTER TABLE; the ODM mappings stay unchanged. (Superseded in round 32:) Sequence 0 (a legacy event) is stored as NULL, and the skip rule is `request_seq` not NULL and `request_seq >= sequence`: two legacy events keep the last-processed-wins behaviour, a late legacy event against a stored real sequence is skipped and a real sequence against a stored NULL is processed. The row lock is
   `UserRepositoryInterface::findForUpdate()` in `UpdateUserCommandHandler`, wired in T14.3.3, so the rule takes effect once S33.4 and S14.3 have merged, with no new edge and no wave
   change. T14.2.6 gains a late older event case, a same-second case, a two-legacy-events case and a late-legacy-event case.

The waves, the dependencies and the critical path are unchanged. Counts after this round: unchanged (35 stories, 213 tasks,
45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 32 (automated review of 94d04a7)

The follow-up on thread 4897618972 (user-service PR #577) was checked against the text before the fix.

1. Concurrent e-mail change subscribers: VALID. The subscriber took the user row `FOR KEY SHARE`, which does not conflict with
   itself, and `FOR UPDATE` on the request row locks nothing when no row exists. Under READ COMMITTED an older event could read
   no request, pause, and replace a newer request that committed meanwhile. The subscriber now takes
   `SELECT 1 FROM users WHERE id = :id FOR NO KEY UPDATE` before the own-rows lookup, the comparison and the replace, so the
   subscribers of one user serialise; the other writers keep `FOR KEY SHARE`, which does not conflict with it. The request-row
   `FOR UPDATE` was removed in this round: ordering comes from the user-row counter (item 2), so the final design has no request-row lock. The subscriber takes the user row first and the request row it writes second, as `findForUpdate()` of T14.3.3 does; the consume of cancel and confirm is a separate transaction that commits before they lock the user row (round 34), so there is no
   cycle and no deadlock.
   The `FOR KEY SHARE` statement of round 31 for this subscriber is superseded in round 32. The general `FOR KEY SHARE` rule of US-ADR-9 and T14.2.3 now names this exception. T14.2.6 gains the interleaving.
2. A follow-up (automated review) on the confirm path: VALID. Confirm and cancel consume the request with `DELETE ... RETURNING` in a
   transaction that commits before the user update, so a delayed older event could read the old `users.email` and no request
   row, and recreate the request. The option chosen is the counter on the user row: the subscriber skips an event whose
   `sequence` is below `users.email_change_seq` (read under its `FOR NO KEY UPDATE` lock), or whose `oldEmail` is no longer
   `users.email`. The counter is incremented before an event is published, so it equals the
   `sequence` of the latest event only while no cancel or withdrawal has happened since, and any older event is rejected even when the request row is gone; this also removes `email_change_requests.request_seq`
   and its NULL rules (reintroduced in round 35 as `NOT NULL DEFAULT 0`, for the cancel and confirm guard) (round 31 item 3 and its legacy cases are superseded in round 32). The counter also increments on a
   withdrawal and on the cancel path (the token consume stays in the resolver; `CancelEmailChangeCommandHandler` re-reads the user with `findForUpdate()` and `User::cancelEmailChange()` increments the counter in the command transaction), so a late event of
   a withdrawn or cancelled request is skipped. The confirm handler re-reads the user with `findForUpdate()` and applies `completeEmailChange()` only while `users.email` equals the request's `oldEmail` and `users.pending_email` equals its `newEmail`, else it throws `EmailChangeSupersededException` (round 33: a delayed confirm could overwrite a newer pending change). A legacy event (0)
   is processed while the counter
   is 0 and skipped after a real request. The other option, moving the confirm delete into the update transaction, was not
   taken: it changes the confirm and cancel resolvers and still needs the guard for a withdrawal. `users` gains
   `email_change_seq` in the section 3 columns line. A redelivery whose own rows exist writes nothing (no request, no token, no mail). T14.2.6 gains the confirm interleaving and the replay of the latest event after confirm.
3. No wave, dependency or task count changes, so the waves, the schedule and the critical path are unchanged.

Counts after this round: unchanged (35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 33 (automated review of 065f6d0)

Each finding was checked against the text and `ConfirmEmailChangeCommandHandler` before the fix.

1. A delayed confirm overwrote a newer pending change: VALID. The resolver consumes the request token before the command runs,
   and the handler never compared the user row with the request, so a confirm whose consume succeeded while the user row had
   already moved on (a newer request or a withdrawal committed in between) still applied its address. A confirm after the newer
   event replaced the request, after a cancel or after a withdrawal fails earlier, at the consume (`EmailChangeTokenNotFoundException`). The handler now re-reads the user with `findForUpdate()` in its
   command transaction and checks first, before the expiry and duplicate-address branches, that `users.email` equals the
   request's `oldEmail` and `users.pending_email` equals its `newEmail`; otherwise it throws `EmailChangeSupersededException`
   (409 Conflict) and changes nothing. Those two branches cancel the pending change, so they run only after the check, on the
   locked user; without that order a stale expired or duplicate-address confirm would still kill a newer request.
   `completeEmailChange()` does not bump the counter. The text "the confirm path is unchanged" of round 32 is superseded in
   round 33. T14.2.6 gains the delayed confirm case, with the expired and duplicate-address variants and the 409 assertion; the handler and the exception (mapped to 409, next to `EmailChangeTokenExpiredException`, which maps to 400) join the T14.3.3 Files list.
2. Contradictory request-row lock text: VALID. The final design has no request-row lock (the subscriber and the handlers lock
   the user row, then change the request row they write, superseded for the consume in round 34); ordering comes from the user-row counter. The round 32 sentence
   that the request-row `FOR UPDATE` stays is replaced accordingly (superseded in round 33).
3. The counter equals the latest sequence only until a cancel or withdrawal: VALID. The text now says the counter is at least
   the sequence of every published event and equals it only while no cancel or withdrawal has happened since the latest
   request; an older request's event is always below it. The T14.2.6 case "the older event, still the latest" holds.

No wave, dependency or task count changes, so the waves, the schedule and the critical path are unchanged. Counts after this
round: unchanged (35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 34 (automated review of 564264e)

Each finding was checked against `CancelEmailChangeCommandHandler`, `CancelEmailChangeCommand` (it carries `$request`) and
`AbstractEmailChangeTokenMutationResolver` before the fix.

1. A stale cancel could clear a newer pending change: VALID. The resolver consumes the cancellation token first, and the
   handler only locked the user and cancelled. It now re-reads the user with `findForUpdate()` and checks first that
   `users.email` equals the consumed request's `oldEmail` and `users.pending_email` equals its `newEmail`; otherwise it throws
   `EmailChangeSupersededException` (409) and changes nothing (no counter bump, no delete). Only then does
   `User::cancelEmailChange()` run and increment the counter. T14.2.6 gains the stale cancel case, including the window in
   which the newer event is not yet processed. The cancel wording of rounds 32 and 33 is superseded in round 34, and its address-only guard in round 35.
2. Lock-order text: VALID. The consume (`DELETE ... RETURNING`) runs in the resolver, outside the command transaction, and
   commits before the handler locks the user row, so cancel and confirm never wait for the user row while holding a
   request-row lock. The paragraph in US-ADR-19, the T14.2.3 sentence and the round 32 and 33 sentences are reworded; the
   statement of round 33 item 2 that the handlers lock the user row and then the request row is superseded in round 34.
3. No wave, dependency or task count changes, so the waves, the schedule and the critical path are unchanged. Counts after
   this round: unchanged (35 stories, 213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 35 (independent review of d754fe9)

1. The address-only guard of cancel and confirm missed a repeat request to the same new address: it bumps the counter and
   replaces the request row, yet `users.email` and `users.pending_email` still match, so a stale cancel or a stale expired or
   duplicate-address confirm passed and `deleteByUserId()` deleted the newer row. VALID. The guard is now a sequence check:
   the subscriber stores the event's `sequence` in `email_change_requests.request_seq bigint NOT NULL DEFAULT 0` (the column
   removed in round 32 for the stale-event rule is reintroduced for this other purpose; the stale-event rule still compares
   with `users.email_change_seq`), and the cancel and confirm handlers, after `findForUpdate()` and before the expiry and
   duplicate-address branches, require `users.email` equal to the request's `oldEmail` and `users.email_change_seq` equal to
   its `request_seq`, else `EmailChangeSupersededException` (409) with nothing changed. A legacy or imported row has `request_seq` 0 and is
   written only while the counter is 0, so plain equality accepts it until the first request, withdrawal or cancel and rejects it
   after; no separate fallback is needed (superseded in round 36). T14.2.6 gains a legacy request case.
2. The consume has already deleted the consumed row, and after the guard the cleanup could delete nothing (superseded in rounds 36 and 37: a same-address legacy row can still exist, so the handlers no longer delete by user); the earlier "saves the user and deletes the request" wording is corrected.
   T33.3.3, T33.3.4, the T14.2.3 Files list and T14.2.6 (the same-address repeat request, both windows, 409) are updated.
3. No task, wave or dependency changes, so the waves, the schedule, the critical path and the counts are unchanged (35 stories,
   213 tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 36 (automated review of d483b19)

1. Expired and duplicate-address confirm rejections: VALID. The handler cancelled the pending change and then threw, so the
   command transaction rolled the cancellation back after the resolver's consume had committed, leaving a pending address with
   no request. The handler now cancels, saves and returns a `ConfirmEmailChangeCommandResponse` (`src/User/Application/DTO/`, implementing `CommandResponseInterface`, always returned with an outcome of applied, expired or duplicate address); `ConfirmEmailChangeMutationResolver` narrows it with `CommandResponseTypeGuard::expect()`, as `SignInCommandDispatcher` does, and throws for the
   two rejections; the shared resolver base ignores the dispatch result today, so the confirm resolver needs its own override or a hook; the resolver then throws `EmailChangeTokenExpiredException` or `DuplicateEmailException`, so the cancellation commits
   before the error response and survives it. A verification case is added.
2. Legacy A consumed, legacy B stored: VALID. Both carry `request_seq` 0 and the counter stays 0, so A's cancel or confirm
   passed the equality and the user-wide cleanup deleted B. Resolution: every new store follows a counter bump, so a row from
   an event with a sequence has `request_seq` of at least 1 and never reads as 0; a legacy row (event without a sequence) is
   accepted only while the counter is 0 and `users.pending_email` equals its `newEmail`, which rejects A when B has another
   address; and the handlers no longer delete by user (the consumed row is already gone, so a token-hash cleanup is a no-op), so B is untouched. The
   same-address legacy case in the deploy window is the accepted residual: if A is confirmed, the address is applied and B's link then fails the guard with 409, harmlessly; if A is cancelled, the pending change is cleared, the counter goes to 1 and B is rejected with 409, so the user asks again. Round 35's statement of the legacy rule is superseded in
   round 36. T14.2.6 gains "legacy A consumed, legacy B stored, A's cancel or confirm: B unchanged".
3. Both resend paths: VALID. `ResendEmailMutationResolver` also read `findByUserId`. The REST `ResendEmailProcessor` and the
   GraphQL resolver now both load the throttle state from the committed head; T14.2.6 runs the failed-owner-write case through
   both. No task, wave or dependency changes, so the waves, the critical path and the counts are unchanged (35 stories, 213
   tasks, 45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

### Round 37 (automated review of a3e568e)

1. "No newer row can exist after the guard": VALID wording defect. A same-address legacy row can exist (both rows carry
   `request_seq` 0 and the same `pending_email`). The text now says the guard rejects any newer sequenced request and any
   legacy request to a different address, and that the same-address legacy case is the recorded residual; the claim is removed
   from US-ADR-19, T14.3.3 and round 35 item 2. A grep of the bundle finds no other "no newer row" wording.
2. T14.2.6 legacy case: "B's request and link are unchanged" now holds when B is to a different address; in the same-address
   case B's link returns 409 after A is confirmed or cancelled, as the residual states.
3. Round 36 item 1 no longer repeats that the resolver reads the response after the synchronous dispatch.
4. Follow-up on 6dfceec: T14.2.6 no longer says every case leaves the user and the counter unchanged; that now holds only
   for the requests rejected with `EmailChangeSupersededException`, not for the same-address legacy residual, where confirming A changes the address and
   cancelling A moves the counter. US-ADR-19 drops the self-contradicting "once the guard has passed"; US-ADR-19 and T14.3.3 now state
   directly why the handlers no longer delete by user: a same-address legacy row can still exist.
5. No task, wave or dependency changes, so the waves, the critical path and the counts are unchanged (35 stories, 213 tasks,
   45 US-FR, 18 US-NFR, 19 US-ADR, 12 OQ, 20 F, 34 B).

The checksum table below was regenerated after the final Prettier run. It has no line-count column.

## 9. Artifact checksums

| File                          | SHA-256                                                            |
| ----------------------------- | ------------------------------------------------------------------ |
| `architecture.md`             | `7da1feb73a9a409c998c60f8ca8a0c0d340b3dc15972cb8be11841aed9f635ad` |
| `epics.md`                    | `af927f3ca84018a43c7108baebfc5a85bab550acaf5bcb1f30b27a2abeb19495` |
| `implementation-readiness.md` | `37315bc8a55b297edc65949e49420b90c54e70b81d43953c9fa46fa60ab33511` |
| `prd.md`                      | `42f2bb4f3ef1823c2a8d38380f0fe62c31e773ebca8e05078f5ced8d773ec989` |
| `product-brief.md`            | `7c1296d310c3abb0a983b5186efc33969794b9db6120d347c13e38409f692d35` |
| `research.md`                 | `4e5c9d19b3239796503203b647e63cdc69f341c7a90770fac1ba95232ca05934` |

This file cannot contain its own hash.
