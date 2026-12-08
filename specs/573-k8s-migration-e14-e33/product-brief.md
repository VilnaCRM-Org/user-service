# Product brief: user-service on Kubernetes with PostgreSQL

Bundle: `specs/573-k8s-migration-e14-e33/` · Epics: E14 (#573), E33 (#572), user-service slices of E21
and E28 · Status: planning, approved strategy v1.0 of 2026-12-06 · Predecessor: `research.md`.

## 1. Why this exists

The product owner approved a Kubernetes-native platform to replace the Terraform/Pulumi stacks
(`specs/issue-307-k8s-native-platform/migration-strategy.md` in VilnaCRM-Org/bootstrap-infrastructure#311).
user-service is the first PHP service to move (phase P3). Today it is built for AWS: MongoDB through
Doctrine ODM, SQS queues, EMF metrics on CloudWatch logs, SES through an AWS SDK transport and an image
that runs as root and generates its own keys. None of that runs on the target platform, which offers
PostgreSQL 19 (CloudNativePG with PgBouncer), Kafka, a standalone Valkey, VictoriaMetrics, GO Feature
Flag and Argo CD with signed images.

## 2. The change in one paragraph

Make user-service a hardened, flag-controlled, Kafka-and-Prometheus service with no SQS or SES SDK transport (and no AWS SDK at all unless OQ-8 keeps it as the S3 client of the avatar store), and move its
persistence from MongoDB to PostgreSQL 19 through Doctrine ORM, without changing any observable behaviour
of the REST and GraphQL API, OAuth 2.0 (its contract; under A1-false user-bound OAuth tokens and codes are not carried over, so OAuth users sign in once, `US-ADR-14`), first-party sessions and refresh tokens, two-factor authentication or social
sign-in. The move is protected by tests that pin today's behaviour before any code changes, by a P0 spike
on the risky cases, and by a rehearsed data migration that is built even though the strategy assumes
(A1-true) there is no live data.

## 3. Users and what they need

| Who                                         | Need                                                                                                                                                                              | How this plan serves them                                                                                               |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| API consumers (CRM, website, third parties) | the same endpoints, tokens and error formats                                                                                                                                      | behaviour-pinning tests first (S33.1); contract diffs stay green (`openapi-diff`, GraphQL inspector, Schemathesis)      |
| Signed-in end users                         | first-party sessions, refresh tokens, 2FA and recovery codes survive the move; under A1-false user-bound OAuth tokens and codes do not and OAuth users sign in once (`US-ADR-14`) | keys are sealed and never regenerated (S14.10); atomic guards keep single-use semantics (S33.8)                         |
| Service developers                          | a repository that builds, tests and deploys by the platform pattern                                                                                                               | chart, Tiltfile, workflows, `make` targets (S14.7, S14.9)                                                               |
| SRE and release manager                     | zero-downtime releases, bounded blast radius, a way back                                                                                                                          | expand-only migrations, canary, flag ladder, dark promotion (S14.8, S14.12, S14.13)                                     |
| Product owner                               | a reversible cutover with a known freeze time and a cost under the platform budget                                                                                                | rehearsal with a 15-minute freeze limit (S14.11, S33.12); human-only gates                                              |
| Security and maintainers                    | no weaker controls after the move                                                                                                                                                 | quality gates and protected config unchanged; unique and single-use guarantees pinned and preserved                     |
| Operators and on-call                       | keep the views and alarms that the AWS stack gave, and be told in Slack and in a GitHub issue                                                                                     | dashboard, alert rules with runbook links, SLO burn rates, audit lines, dead-letter redrive (S14.15 to S14.18)          |
| Release manager                             | a release proven on the running service before it reaches users, never less than today                                                                                            | full gate on the exact SHA before publish, deployed smoke in TEST, read-only smoke and rollback in prod (S14.7, S14.14) |

## 4. Scope

In scope (this repository):

1. E14 stories S14.1 to S14.18: image, probes, timeouts, keys, idempotent consumers, Kafka and outbox,
   `user.events.v1`, Prometheus metrics and JSON logs, SMTP mail, removal of the SQS and SES transports (and of `aws/aws-sdk-php` unless OQ-8 keeps it for the S3 avatar store), OpenFeature
   with GO Feature Flag, chart and values, Tilt fragment, route file, CORS, workflows and promotion
   plumbing, workers, PreSync migrations, suites on PostgreSQL 19, sealed keys, A1-false rehearsal,
   exposure ladder, dark promotion and egress tests, and the parity stories S14.14 to S14.18 (post-deploy gate in TEST and prod, dashboard, alerts and runbook, Valkey loss behaviour, dead-letter retention and redrive, authentication audit events), with the repository parts of the publish precondition, the reviewer gate and the secret register in S14.7 and S14.10.
2. E33 stories S33.1 to S33.12: pinning tests, schema design, entities and expand-only migrations, eleven
   repositories (including passkeys, e-mail change and social unlink), five League OAuth adapters, five custom types, partial unique index, expiry replacement
   for pending 2FA, atomic guards, Pooler safety, removal of ODM, export tool, dual-read verifier,
   data-migration rehearsal.
3. The user-service slices of the P0 spikes: S21.1, S21.2, S21.3, S21.5 (ORM on PostgreSQL 19) and S28.2
   (PHP OpenFeature provider).

Out of scope (owned elsewhere or deferred):

- Chart library `vilna-service`, shared Kafka transport, outbox and idempotency middleware package,
  reusable workflows, admission policy, the relay proxy, CNPG and Pooler themselves, Valkey: delivered by
  bootstrap-infrastructure (E2, E5, E7, E8, E9) and php-service-template (E13). This repository consumes
  them (dependencies are listed per story).
- Moving rate limiting to the API gateway (a separate direction from the product owner; in-app limiters
  stay unchanged here).
- Fixes for open user-service bug and security issues (#317, #464, #468, #471 to #478, #530 to #533, #535,
  #553 and others) are done one at a time through the PHP SDLC plugin. Where an org story names an issue
  number (#471, #531, #532, #533, #536) the story here carries the part the migration needs and links the
  issue; it does not widen scope.
- A/B analysis of flag evaluations, core-service (E15, E32), api-gateway-service (E16), notification
  service, crm and website.
- Per-pull-request preview environments (org decision P-D2: previews are for crm and website only; user-service keeps local k3d with Tilt and the k3d install of S36.32), a pager beyond Slack and the GitHub issue (P-D4), and an authenticated synthetic sign-in probe in prod.
- Any production code change in this pull request: the bundle is planning only.

## 5. Success criteria

- **Criterion:** No AWS or MongoDB left
  - Measure: `composer.json` has no `aws/*` (except `aws/aws-sdk-php` as the S3 avatar client if OQ-8 keeps it), `symfony/amazon-*`, `mongodb/*`, `doctrine/mongodb-odm*`, `api-platform/doctrine-odm`; CI grep gates for `Emf`, `Aws\`, `DocumentManager` pass; `docker-compose.yml`, `docker-compose.override.yml` and `docker-compose.load-tests.yml` have no MongoDB or LocalStack.
    These criteria are scoped to production and runtime images, production Composer requirements and the normal CI and compose paths; the isolated A1-false legacy tooling (allow-list LT-1 to LT-9 of `US-ADR-14`, including `mongodb/mongodb` in `require-dev`, the `legacy_migration` stage and `docker-compose.rehearsal.yml`) is excepted until the follow-up T14.11.4 deletes it after
    the production switch is recorded or, when A1 is true, after the decommission is recorded
  - Source: FR-58, FR-66
- **Criterion:** Behaviour preserved
  - Measure: pinning tests (S33.1) pass before and after with every pinned outcome preserved; OQ-7 is decided (option A, no cascade), so the client-removal expectations (B19) are preserved as observed
  - Source: R4
- **Criterion:** Suites green on PostgreSQL 19
  - Measure: `make ci` green with unit coverage 100 percent, Infection MSI 100, PHPInsights 100/94/100/100, Deptrac 0, Psalm 0
  - Source: FR-58, FR-66, NFR-29
- **Criterion:** Deploys by the platform pattern
  - Measure: chart renders and passes admission fixtures; first release PR merged by the org GitHub App; digest-signed multi-arch image
  - Source: FR-35, FR-41, FR-45
- **Criterion:** Safe exposure
  - Measure: flag `user-service.k8s-exposure` rehearsed QA to 100 and back to 0 in test; dark promotion to prod with only the QA cohort
  - Source: FR-75
- **Criterion:** Data move rehearsed (A1-false)
  - Measure: counts, indexes and checksums equal; freeze at most 15 minutes recorded
  - Source: FR-73
- **Criterion:** Budgets
  - Measure: p95 budget alerts and memory budget met in load and soak; egress tests pass under enforced NetworkPolicy
  - Source: NFR-21, NFR-19
- **Criterion:** Release gated
  - Measure: `make ci-release` green on the exact SHA before any image is built; `deploy/verify` green in TEST before promotion; a failing prod smoke rolls the canary back; no lane that ran before is removed or loosened
  - Source: FR-81, NFR-33
- **Criterion:** Operable
  - Measure: dashboard and alert rules with runbook links render from the chart; a severity-1 alert reaches Slack and opens an issue; authentication audit lines reach the 400-day archive; dead-letter topics keep 14 days
  - Source: FR-85, FR-84, FR-92
- **Criterion:** Parity traced
  - Measure: every weaker or gap row of the parity audit maps to a story, a task or a signed residual (`epics.md` section 7)
  - Source: NFR-33

## 6. Constraints and assumptions

- Repository rules win over plugin defaults: `AGENTS.md`, `.claude/skills/**`, make targets only, no
  lowered thresholds, no edits to protected config to make a check pass (`deptrac.yaml` layer changes for
  Prometheus, OpenFeature, the shared Kafka package and the removed or narrowed `Aws` layer need a maintainer under the
  `approved-config-change` label).
- Commit and PR titles follow `type(#issue): subject`; hooks are never bypassed; PRs are finished one at
  a time.
- Assumption A1 (no live data) comes from S30.3. Both branches are planned; the A1-false branch is built
  as tooling and rehearsed, and is switched on only by a human decision.
- Assumption A2: PostgreSQL 19 is available as an official image for compose and CI and as a CNPG image
  in the cluster by P3 (E25 spike).
- Assumption A3: php-service-template E13 delivers the Kafka transport, outbox, idempotency middleware,
  metrics bundle and the reference layout before S14.3 and S14.4 start (wave dependencies below).
- Assumption A4: bootstrap-infrastructure delivers the `quality_target` input of `service-publish.yml` (S36.1), the verify Job template and the `deploy/verify` status (S36.2), the prod post-sync smoke (S36.4), the per-service reviewer switch (S36.41), the rendered diff (S36.28) and the k3d install (S36.32) before the repository tasks that use them, and the shared publish
  workflow can build and sign a second image (the test runner of T14.14.2). Not yet confirmed with the org.
- Assumption A5: the signed availability and recovery record of S36.44 has a location and a format that `flags-lint` can read (T14.12.3). Not yet confirmed with the org.

## 7. Risks (headline)

| ID     | Risk                                                                                                                                                                               | Mitigation (detail in `architecture.md`)                                                                                                                               |
| ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R4     | ORM move changes behaviour (adapters, guards, types, unique index, expiry)                                                                                                         | pinning tests first; P0 slice; behaviour matrix in S33.1                                                                                                               |
| R8     | duplicate side effects under at-least-once Kafka; residual duplicate e-mail (SMTP is at-least-once) after the provider accepts and before the delivery record is marked (accepted) | S14.2 idempotency per handler and subscriber, static check; durable mail-delivery record with lease and fencing token, stable `Message-ID`                             |
| R36    | data loss in the A1-false export                                                                                                                                                   | export through the mapping, dual-read verifier, rehearsal, old store kept                                                                                              |
| R39    | schedule (43 engineer-days in E33 plus 51 in E14; 31 of them on the repository part of the P3 critical path)                                                                       | S21.6 reconciliation (org IR-17); parts that need only compose (S33.1 to S33.8) may start early if a PHP engineer is free, which the schedule does not count (org R39) |
| US-R1  | worker-mode `EntityManager` closed after a failed flush                                                                                                                            | reset policy and test in S33.4 (`US-ADR-8`)                                                                                                                            |
| US-R2  | coverage and mutation gates (100 percent) make a 102-file test rewrite the dominant cost                                                                                           | tasks list the test files per story; estimate reconciliation in `epics.md`                                                                                             |
| US-R8  | the deployed smoke is a subset and is read as a replacement for a legacy lane                                                                                                      | the test-gate map; `check-gate-lanes`; the full Behat suite stays on every PR and on the merged SHA (US-ADR-16)                                                        |
| US-R9  | the deployed smoke changes data in TEST or, if mis-pointed, in prod                                                                                                                | synthetic accounts only, cleanup that fails the Job, a read-only prod suite that the template enforces                                                                 |
| US-R10 | audit lines hold a source address for 400 days (personal data)                                                                                                                     | allow-listed fields, no e-mail, OQ-11, locked archive with write-only roles                                                                                            |
| US-R11 | a required reviewer on prod promotion conflicts with automatic promotion and can slow an incident fix                                                                              | the expedited path keeps the reviewer; OQ-10 lets the owner choose the set                                                                                             |
| US-R12 | single-zone outage becomes a rebuild, which the AWS stack avoided with two zones                                                                                                   | accepted by the owner (P-D7); RTO and RPO measured and signed (T14.13.6, S36.44) before any step above 5 percent                                                       |

## 8. Open questions (recorded, defaults chosen)

- **ID:** OQ-1
  - Question: Which user events and fields does `user.events.v1` carry for the gateway (e-mail is PII)?
  - Default used in this plan: ids and event name only, plus the minimum the gateway story S16.x asks for; confirm in S14.3 review
- **ID:** OQ-2
  - Question: Expiry cleanup for pending 2FA: CronJob or Valkey key?
  - Default used in this plan: CronJob running a Symfony command (`US-ADR-5`); S21.2 may flip it
- **ID:** OQ-3
  - Question: Add foreign keys between user-context tables? (repo OQ-3; not the org OQ-3 on malformed cursors)
  - Default used in this plan: no, parity with ODM; revisit after the move (`US-ADR-2`)
- **ID:** OQ-4
  - Question: Keep custom League adapters or adopt the bundle's Doctrine persistence?
  - Default used in this plan: keep and port the five adapters (`US-ADR-6`)
- **ID:** OQ-5
  - Question: Who runs `league:oauth2-server:clear-expired-tokens` and a cleanup for other expiring rows?
  - Default used in this plan: nobody does today; add to the same CronJob as an optional follow-up, not in scope
- **ID:** OQ-6
  - Question: Names of the two internal topics (`user.mail.v1`, `user.registrations.v1`) beyond `user.events.v1`?
  - Default used in this plan: those names, `user.` prefix per FR-31; maintainers confirm in the S14.3 review
- **ID:** OQ-7
  - Question: If B19 shows that tokens of a removed OAuth client still validate on ODM, may the ORM tighten this with `ON DELETE CASCADE`?
  - Default used in this plan: Decided 2026-12-06, option A: no cascade. Tokens of a removed client are removed only when they expire, and B19 stays the guard (`US-ADR-2`, F14)
- **ID:** OQ-8
  - Question: After SQS and SES are gone, `aws/aws-sdk-php` is still used by the S3 avatar store (`S3ClientFactory`, F15). Keep it for that, or move the avatar store to a non-AWS S3 client?
  - Default used in this plan: keep `aws/aws-sdk-php` for `S3ClientFactory` only, with an exact-path exception in `no-aws-check` and an `Aws` Deptrac layer reduced to S3, until maintainers decide; answered before S14.5
- **ID:** OQ-9
  - Question: What availability target do the sign-in and registration SLOs of S14.15 use?
  - Default used in this plan: proposal only: 99.5 percent over 30 days for `POST /api/signin` and `POST /api/users`. No document of this bundle derives it, and the platform bundle (`bootstrap-infrastructure`, `specs/issue-307-k8s-native-platform/prd.md`, NFR-1) calls the same number a planning assumption, not a strategy value; the owner sets the target before S14.15 merges
- **ID:** OQ-10
  - Question: Which services need a required reviewer on prod promotion (org S36.41)?
  - Default used in this plan: user-service and api-gateway-service only, as the org default; the owner decides the final set before the first prod promotion
- **ID:** OQ-11
  - Question: May audit lines keep the full source address for 400 days?
  - Default used in this plan: yes, in the locked archive with write-only roles and no e-mail in the line; a privacy review confirms before S14.18 reaches prod
- **ID:** OQ-12
  - Question: How does the deployed smoke observe the confirmation mail in TEST?
  - Default used in this plan: it does not read mail: it asserts the 201 of the registration and the follow-up read; a TEST mail sink from the platform would let T14.14.1 add the mail step, and the full mail path stays proven by `make ci` on the SHA
