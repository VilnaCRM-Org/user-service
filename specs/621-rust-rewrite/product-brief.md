# Product brief: user-service in Rust on Kubernetes (#621)

## Problem

user-service is the VilnaCRM identity service: registration, sign-in, sessions, two-factor authentication, passkeys, social sign-in, an OAuth 2 authorization server, profile and e-mail changes, password reset and avatars. It is written in PHP on Symfony, API Platform and MongoDB, and its runtime is bound to AWS (SQS, SES, S3, CloudWatch EMF, LocalStack). The AWS accounts were emptied on 2026-12-11 and the organisation moves to a Kubernetes platform with PostgreSQL (CloudNativePG), PgBouncer, Valkey, Kafka and SMTP. The other new services (notification-service, api-gateway-service) are Rust workspaces derived from `rust-service-template`; user-service is the outlier, and its PHP migration path (E33 ODM to ORM, E14 on Kubernetes) would keep a second stack alive.

## Users

| User | Need |
| --- | --- |
| Front-end applications (CRM web, mobile) | The same REST and GraphQL contract, cookies, error documents and status codes, so no client changes. |
| api-gateway-service | RS256 access tokens it can verify, a trusted client-address header, a route file generated from the OpenAPI snapshot. |
| notification-service | The unchanged `notifications` record and `user.account.*` codes. |
| Other services | `user.events.v1` account events through Kafka. |
| Maintainers and on-call | One stack (Rust), the template's gates, Helm values per environment, dashboards, alerts with runbooks, redrive tooling. |

## Goals

1. Replace the PHP code base with a Rust workspace derived from the template, in this repository, in one pull request.
2. Keep the external contract: 35 REST operations, the GraphQL schema, cookies, headers, error shapes and localisation.
3. Prove parity with the existing acceptance suite: all scenarios of the feature files pass against the Rust service (813 scenarios in 36 PHP files at planning time; 918 scenarios in 43 files on 2026-12-23).
4. Run on the Kubernetes stack without AWS: PostgreSQL 19 behind PgBouncer, Valkey, Kafka with an outbox, SMTP, an S3-compatible object store, GO Feature Flag.
5. Meet the template gates and the open k8s-migration requirements that still apply, and record a disposition for every open issue.

## Scope

In scope: the Rust workspace and every behaviour of the PHP service; the migrations of the relational schema; the messaging, mail, storage, flags and observability adapters; the workers and commands; ported tests (unit, integration, cucumber, load, Schemathesis); the Helm chart and deploy assets; CI workflows; documentation, skills and the architecture model; removal of the PHP code base.

Out of scope: data migration from MongoDB (there is no data); installing the cluster, CNPG, Kafka, Valkey or Argo CD; moving the in-app rate limiters to the gateway (a later change); human rehearsals (exposure ladder, dark promotion, key rotation).

## Success criteria (traced to the issue)

| # | Criterion | Issue criterion | Measure |
| --- | --- | --- | --- |
| SC-1 | Every REST operation and GraphQL query and mutation behaves as before | AC 1 | `make openapi-diff` and `make graphql-diff` against `main` report no breaking change; `make schemathesis-validate` passes |
| SC-2 | All scenarios pass (813 in the 36 PHP files; 918 in 43 files on 2026-12-23) | AC 2 | `make e2e-tests` runs every feature file with 0 failed and 0 skipped steps; a run at the merged head gave 879 scenarios and 5,069 steps, all passed (`evidence/gate-runs.md`) |
| SC-3 | PHP unit and integration behaviour is covered and the template gates pass | AC 3 | `make tests-with-coverage` at 100 % lines and functions, every other gate of `make ci` green |
| SC-4 | Every open k8s-migration issue is met or deferred with a reason | AC 4 | the disposition table of `prd.md` has one row per open issue and PR, each with a story or a reason |
| SC-5 | Every security fix is preserved with a test | AC 5 | each UR-SEC row of the traceability table names the story and the test that proves it |
| SC-6 | FR/NFR review gate, black-box QA and CI pass | AC 6 | the FR/NFR gate records 5/5 per requirement; QA report clean; all required checks green on the PR |
| SC-7 | No AWS or legacy stack remains | target stack | the no-legacy gate finds no `aws-*`, SQS, SES API, EMF, LocalStack, MongoDB or PHP file |

> Assumption: SC-2 counts 36 files because the tree holds 36 feature files with 813 scenarios; the issue's "37 files" is a miscount, while its scenario total is right.
