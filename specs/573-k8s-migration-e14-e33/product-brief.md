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
of the REST and GraphQL API, OAuth 2.0, sessions, refresh tokens, two-factor authentication or social
sign-in. The move is protected by tests that pin today's behaviour before any code changes, by a P0 spike
on the risky cases, and by a rehearsed data migration that is built even though the strategy assumes
(A1-true) there is no live data.

## 3. Users and what they need

| Who                                         | Need                                                                               | How this plan serves them                                                                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| API consumers (CRM, website, third parties) | the same endpoints, tokens and error formats                                       | behaviour-pinning tests first (S33.1); contract diffs stay green (`openapi-diff`, GraphQL inspector, Schemathesis) |
| Signed-in end users                         | tokens, sessions, 2FA and recovery codes survive the move                          | keys are sealed and never regenerated (S14.10); atomic guards keep single-use semantics (S33.8)                    |
| Service developers                          | a repository that builds, tests and deploys by the platform pattern                | chart, Tiltfile, workflows, `make` targets (S14.7, S14.9)                                                          |
| SRE and release manager                     | zero-downtime releases, bounded blast radius, a way back                           | expand-only migrations, canary, flag ladder, dark promotion (S14.8, S14.12, S14.13)                                |
| Product owner                               | a reversible cutover with a known freeze time and a cost under the platform budget | rehearsal with a 15-minute freeze limit (S14.11, S33.12); human-only gates                                         |
| Security and maintainers                    | no weaker controls after the move                                                  | quality gates and protected config unchanged; unique and single-use guarantees pinned and preserved                |

## 4. Scope

In scope (this repository):

1. E14 stories S14.1 to S14.13: image, probes, timeouts, keys, idempotent consumers, Kafka and outbox,
   `user.events.v1`, Prometheus metrics and JSON logs, SMTP mail, removal of the SQS and SES transports (and of `aws/aws-sdk-php` unless OQ-8 keeps it for the S3 avatar store), OpenFeature
   with GO Feature Flag, chart and values, Tilt fragment, route file, CORS, workflows and promotion
   plumbing, workers, PreSync migrations, suites on PostgreSQL 19, sealed keys, A1-false rehearsal,
   exposure ladder, dark promotion and egress tests.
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
- Any production code change in this pull request: the bundle is planning only.

## 5. Success criteria

| Criterion                       | Measure                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Source               |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| No AWS or MongoDB left          | `composer.json` has no `aws/*` (except `aws/aws-sdk-php` as the S3 avatar client if OQ-8 keeps it), `symfony/amazon-*`, `mongodb/*`, `doctrine/mongodb-odm*`, `api-platform/doctrine-odm`; CI grep gates for `Emf`, `Aws\`, `DocumentManager` pass; `docker-compose.yml`, `docker-compose.override.yml` and `docker-compose.load-tests.yml` have no MongoDB or LocalStack. These criteria are scoped to production and runtime images, production Composer requirements and the normal CI and compose paths; the isolated A1-false legacy tooling (allow-list LT-1 to LT-9 of `US-ADR-14`, including `mongodb/mongodb` in `require-dev`, the `legacy_migration` stage and `docker-compose.rehearsal.yml`) is excepted until the follow-up T14.11.4 deletes it after the production switch is recorded or, when A1 is true, after the decommission is recorded | FR-58, FR-66         |
| Behaviour preserved             | pinning tests (S33.1) pass before and after with every pinned outcome preserved; only if OQ-7 is approved before S33.5 are the client-removal expectations (B19) replaced by separately reviewed and recorded expectations                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | R4                   |
| Suites green on PostgreSQL 19   | `make ci` green with unit coverage 100 percent, Infection MSI 100, PHPInsights 100/94/100/100, Deptrac 0, Psalm 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | FR-58, FR-66, NFR-29 |
| Deploys by the platform pattern | chart renders and passes admission fixtures; first release PR merged by the org GitHub App; digest-signed multi-arch image                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | FR-35, FR-41, FR-45  |
| Safe exposure                   | flag `user-service.k8s-exposure` rehearsed QA to 100 and back to 0 in test; dark promotion to prod with only the QA cohort                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | FR-75                |
| Data move rehearsed (A1-false)  | counts, indexes and checksums equal; freeze at most 15 minutes recorded                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | FR-73                |
| Budgets                         | p95 budget alerts and memory budget met in load and soak; egress tests pass under enforced NetworkPolicy                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | NFR-21, NFR-19       |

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

## 7. Risks (headline)

| ID    | Risk                                                                                                                                                                               | Mitigation (detail in `architecture.md`)                                                                                                                               |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R4    | ORM move changes behaviour (adapters, guards, types, unique index, expiry)                                                                                                         | pinning tests first; P0 slice; behaviour matrix in S33.1                                                                                                               |
| R8    | duplicate side effects under at-least-once Kafka; residual duplicate e-mail (SMTP is at-least-once) after the provider accepts and before the delivery record is marked (accepted) | S14.2 idempotency per handler and subscriber, static check; durable mail-delivery record with lease and fencing token, stable `Message-ID`                             |
| R36   | data loss in the A1-false export                                                                                                                                                   | export through the mapping, dual-read verifier, rehearsal, old store kept                                                                                              |
| R39   | schedule (43 engineer-days in E33 plus 39 in E14; 31 of them on the repository part of the P3 critical path)                                                                       | S21.6 reconciliation (org IR-17); parts that need only compose (S33.1 to S33.8) may start early if a PHP engineer is free, which the schedule does not count (org R39) |
| US-R1 | worker-mode `EntityManager` closed after a failed flush                                                                                                                            | reset policy and test in S33.4 (`US-ADR-8`)                                                                                                                            |
| US-R2 | coverage and mutation gates (100 percent) make a 102-file test rewrite the dominant cost                                                                                           | tasks list the test files per story; estimate reconciliation in `epics.md`                                                                                             |

## 8. Open questions (recorded, defaults chosen)

| ID   | Question                                                                                                                                                                        | Default used in this plan                                                                                                                                                                   |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| OQ-1 | Which user events and fields does `user.events.v1` carry for the gateway (e-mail is PII)?                                                                                       | ids and event name only, plus the minimum the gateway story S16.x asks for; confirm in S14.3 review                                                                                         |
| OQ-2 | Expiry cleanup for pending 2FA: CronJob or Valkey key?                                                                                                                          | CronJob running a Symfony command (`US-ADR-5`); S21.2 may flip it                                                                                                                           |
| OQ-3 | Add foreign keys between user-context tables?                                                                                                                                   | no, parity with ODM; revisit after the move (`US-ADR-2`)                                                                                                                                    |
| OQ-4 | Keep custom League adapters or adopt the bundle's Doctrine persistence?                                                                                                         | keep and port the five adapters (`US-ADR-6`)                                                                                                                                                |
| OQ-5 | Who runs `league:oauth2-server:clear-expired-tokens` and a cleanup for other expiring rows?                                                                                     | nobody does today; add to the same CronJob as an optional follow-up, not in scope                                                                                                           |
| OQ-6 | Names of the two internal topics (`user.mail.v1`, `user.registrations.v1`) beyond `user.events.v1`?                                                                             | those names, `user.` prefix per FR-31; maintainers confirm in the S14.3 review                                                                                                              |
| OQ-7 | If B19 shows that tokens of a removed OAuth client still validate on ODM, may the ORM tighten this with `ON DELETE CASCADE`?                                                    | yes, as an explicit maintainer-approved exception to US-NFR-2 recorded before S33.5; otherwise no cascade (`US-ADR-2`, F14)                                                                 |
| OQ-8 | After SQS and SES are gone, `aws/aws-sdk-php` is still used by the S3 avatar store (`S3ClientFactory`, F15). Keep it for that, or move the avatar store to a non-AWS S3 client? | keep `aws/aws-sdk-php` for `S3ClientFactory` only, with an exact-path exception in `no-aws-check` and an `Aws` Deptrac layer reduced to S3, until maintainers decide; answered before S14.5 |
