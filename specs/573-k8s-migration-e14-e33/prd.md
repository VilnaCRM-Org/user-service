# PRD: user-service on Kubernetes (E14) and Doctrine ORM on PostgreSQL (E33)

Bundle: `specs/573-k8s-migration-e14-e33/` · Predecessors: `research.md`, `product-brief.md` · Org
requirements: `specs/issue-307-k8s-native-platform/prd.md` (FR-1 to FR-92, NFR-1 to NFR-35) in
VilnaCRM-Org/bootstrap-infrastructure#311. Every repo requirement below refines at least one org
requirement; the last column names it.

Notation: `US-FR-n` and `US-NFR-n` are user-service requirements. `Sx.y` are org story ids inherited by
`epics.md`. Acceptance criteria are written as testable statements; the full Given/When/Then lists are in
`epics.md`.

## 1. Functional requirements

### 1.1 E14 Run user-service on Kubernetes

- **ID:** US-FR-1
  - Requirement: The production image shall be a slim runtime stage that runs as a non-root user with a read-only root filesystem, contains no composer, git, make, bash or build toolchain, contains no `.env` or `.env.local.php`, and is scanned with no critical Trivy finding. The dev and test stages stay separate targets.
  - Acceptance: image test asserts uid not 0, `touch /x` fails, binaries absent, no `.env*` file; Trivy gate green
  - Org ref: FR-58, NFR-14, FR-40
  - Stories: S14.1
- **ID:** US-FR-2
  - Requirement: `GET /healthz` shall be a real liveness route that performs no downstream call; `GET /api/health` shall remain the readiness route and check PostgreSQL, Valkey and the Kafka broker with bounded timeouts. A missing key Secret shall fail readiness and keep liveness up.
  - Acceptance: Behat health scenarios; unit test for the subscribers; chart probe test
  - Org ref: FR-58, FR-43
  - Stories: S14.1
- **ID:** US-FR-3
  - Requirement: Every outbound call shall have an explicit timeout (database connect and statement, Valkey, Kafka, SMTP, OAuth provider HTTP, FrankenPHP request) and an inventory of them shall be kept in `docs/`.
  - Acceptance: config tests assert each timeout key; inventory table present
  - Org ref: FR-58 (#533)
  - Stories: S14.1
- **ID:** US-FR-4
  - Requirement: Signing and encryption keys (JWT pair, OAuth key pair and encryption key, 2FA encryption key, `APP_SECRET`) shall be read from a mounted Secret; the pod shall never generate keys; the committed `.env` dev `APP_SECRET` shall be rejected in `APP_ENV=prod`.
  - Acceptance: startup check fails on a dev secret; entrypoint has no `jwt:generate-keypair` in prod; key permission test
  - Org ref: FR-58, FR-73, NFR-12
  - Stories: S14.1, S14.10
- **ID:** US-FR-5
  - Requirement: Every Messenger handler and every domain-event subscriber shall be idempotent under redelivery, keyed by message or event id, and a static check shall fail the build for a handler without a declared idempotency strategy. Non-transactional effects (e-mail) shall in addition be claimed in a durable delivery record unique on `(event_id, event_type, subscriber,
message_role)`, written as a pending intent by the writer that creates or saves the token (`RequestPasswordResetCommandHandler`, `SendConfirmationEmailCommandHandler`, or `EmailChangeRequestedEventSubscriber`), in the same transaction as the token state for the PostgreSQL token tables (a transaction of its own for a request-time writer, which leaves the send to the relay; the
    confirmation token lives in Valkey, so it is saved first and the intent is committed after it, and an orphaned token expires harmlessly), (the encrypted payload: recipient,
    subject, body, template name and template context, rendered at send time, encrypted with the AES-256-GCM scheme of the 2FA secret under its own mail payload key, never logged, cleared at the mark and purged by `created_at` after the longest token lifetime (token mail only; a token-free security notice is never skipped (except when the user no longer exists) or purged while
    unsent), with `sent` rows purged by
    `sent_at` and acknowledged `failed` rows by
    `failed_at` after a fixed 30-day window (an unacknowledged `failed` row is never purged); this payload is the only place a raw token is stored (the events carry no token and the mail never goes through a queue or topic), a bounded exception to the hashed tokens of US-NFR-11, limited to this encrypted column and cleared at the mark, purged by `created_at`, or kept on an
    unacknowledged `rcpt_breaker_exhausted` row at most until the longest token lifetime, after which the purge clears it, and the token tables still hold only the hash) and sent only from the committed intent, after a
    currency check against the token's own store (a token
    that
    is gone, replaced, used or expired ends the row `skipped` and is not sent), by the handler or, when a redelivery is
    skipped as already processed, by a mail relay in the
    existing relay worker, then marked sent after the send (or `failed`, with a counter and an alert, for one of five reasons: `permanent_rejection` (recipient-specific), `message_rejected` (a per-message permanent rejection at `DATA`), `max_attempts` (`MAIL_DELIVERY_MAX_ATTEMPTS`), `lease_expired` (each lease takeover counting as one attempt) and `rcpt_breaker_exhausted`, as
    US-ADR-9 defines), with a lease and a fencing token; SMTP delivery is
    at-least-once in the residual window after the provider accepts and before the mark, mitigated by a deterministic `Message-ID`.
  - Acceptance: PHPUnit double-delivery test per handler; static-check test; claim, takeover and stale-token tests of the delivery record
  - Org ref: FR-58 (#531), FR-32
  - Stories: S14.2
- **ID:** US-FR-6
  - Requirement: Messaging shall use the shared Kafka Messenger transport (package from php-service-template E13) with retry and DLQ topics (dead-letter retention and redrive are US-FR-41), keyed by user id; domain events shall be written to a transactional outbox in the same PostgreSQL transaction as the aggregate and relayed to `user.events.v1` at least once (the relay
    producer sets `enable.idempotence=true` to reduce retry duplicates; publication is not exactly-once); account notifications (`notification-events`, `failed-notification-events`) shall use the same transport and outbox and keep writing the existing Kafka topic `notifications` with an unchanged record, so no Redis relay transport remains; no SQS transport, `SqsClient` or
    LocalStack shall remain.
  - Acceptance: integration test with Kafka: key equals user id; after a relay crash and restart no event is lost and any duplicate carries the same `event_id`; consumer test proves deduplication by `(event_id, event_type)`, including a command that publishes three events under one `event_id`; notification record contract test against `BusEnvelopeEncoder`
  - Org ref: FR-58, FR-32, FR-33
  - Stories: S14.3
- **ID:** US-FR-7
  - Requirement: EMF shall be replaced by Prometheus metrics (or OTLP) with bounded labels; `/metrics` shall be served on a management port that is not routed through the gateway; logs shall be JSON on stdout with trace id and without PII; a grep gate shall fail CI on `Emf`, `CloudWatch` or `AWS_EMF`.
  - Acceptance: metric names and labels asserted in tests; log line test; grep gate test
  - Org ref: FR-58, FR-54, NFR-26
  - Stories: S14.4
- **ID:** US-FR-8
  - Requirement: The broker health check shall be a Kafka metadata call and the database health check a `SELECT 1` through the ORM connection.
  - Acceptance: unit and integration tests; Behat health feature
  - Org ref: FR-58
  - Stories: S14.4, S33.10
- **ID:** US-FR-9
  - Requirement: Mail shall be delivered through `MAILER_DSN` (SES over SMTP in test and prod, MailCatcher locally); `symfony/amazon-sqs-messenger` and `symfony/amazon-mailer` shall be removed with the SQS and SES services, env keys and compose services. OQ-8 is open pending org confirmation, and the plan proceeds meanwhile: the avatar store (finding F15) uses `async-aws/s3`,
    an S3-protocol client used
    against R2 with no AWS IAM credentials (it authenticates with a per-namespace R2 S3 API token held in a SealedSecret and an endpoint env, wired through the chart values for the web pods only; the goal is to remove the AWS SDK and IAM credentials, not every storage credential), because the org plan v1.3 row "keep the AWS SDK out" is read as excluding `aws/aws-sdk-php` (this
    reading is reported to the org), so `aws/aws-sdk-php`, the whole `Aws` layer and both ruleset entries are removed and an `AsyncAws` layer narrowed to the avatar-store paths (`S3ClientFactory`, `S3AvatarStorage`) is added. `deptrac.yaml` is
    protected: it changes only through maintainer approval (the `approved-config-change` label).
  - Acceptance: mail integration test; composer gate; `make deptrac` green after the maintainer-approved layer removal
  - Org ref: FR-58, FR-54, NFR-24
  - Stories: S14.5
- **ID:** US-FR-10
  - Requirement: Feature flags shall be evaluated through the OpenFeature PHP SDK with the provider chosen in S28.5; code defaults shall be off; evaluation shall never throw into the request; `deploy/flags/test.yaml` and `prod.yaml` shall exist with a `flags-lint` target (schema, default off, no flag removed while referenced).
  - Acceptance: provider test with relay down returns default; flags-lint fixtures
  - Org ref: FR-52, FR-58
  - Stories: S14.6, S28.2
- **ID:** US-FR-11
  - Requirement: The repository shall follow the strategy 4.2 layout: thin chart over `vilna-service` (`Chart.yaml`, `values*.yaml`, `values.schema.json`, `sealed/`, `tests/`), `release.yaml` untouched by hand, `deploy/routes/user-service.json`, `deploy/flags/`, `deploy/Tiltfile`, and `ci.yml`, `publish.yml`, `promote.yml` calling the reusable workflows; the chart sets CORS
    from `frontendBaseUrl`; the ECR publish workflow and POC publisher scripts shall be retired after the first GHCR publish.
  - Acceptance: helm-unittest, admission fixtures, Behat CORS, template-conformance check
  - Org ref: FR-41, FR-43, FR-45, FR-35, FR-40, FR-58, NFR-28
  - Stories: S14.7, S14.13
- **ID:** US-FR-12
  - Requirement: Background work shall run as separate worker Deployments (batch, domain events and the outbox relay, which also runs the mail relay loop; its `worker-outbox` Deployment is created with the mail relay command in S14.2) with fixed replicas, graceful shutdown and a downstream-free liveness; migrations shall run as an expand-only PreSync Job.
  - Acceptance: chart render test; migration-lint rejects a contract step
  - Org ref: FR-43, FR-58
  - Stories: S14.8
- **ID:** US-FR-13
  - Requirement: Compose and CI shall run unit, integration, Behat, Schemathesis, load and memory tests on PostgreSQL 19 with Valkey, Kafka and an SMTP catcher; CI shall fail on any MongoDB or LocalStack reference in production and runtime images, production Composer requirements and the normal CI and compose paths, except the isolated legacy-tool allow-list LT-1 to LT-9 of
    `US-ADR-14` (exact paths: the export and verifier tooling, the `legacy_migration` image stage and the rehearsal compose profile), which is deleted by a follow-up task (T14.11.4) after the production switch is recorded or, when A1 is true, after the decommission is recorded.
  - Acceptance: `make ci` green; reference gate (fixture: a planted reference outside LT-1 to LT-9 fails; the allow-list paths pass)
  - Org ref: FR-58, FR-66
  - Stories: S14.9, S21.1
- **ID:** US-FR-14
  - Requirement: Application keys shall be generated once per environment and sealed; under A1-false they shall be copied byte for byte from Secrets Manager; startup shall stop if keys differ from the recorded fingerprint under A1-false.
  - Acceptance: two-pod token validation test; fingerprint test
  - Org ref: FR-58, FR-73, NFR-12
  - Stories: S14.10
- **ID:** US-FR-15
  - Requirement: If A1 is false, the service shall provide a rehearsed snapshot, freeze, drain (the freeze first, so no new request is accepted; the old release's web instances are then stopped under graceful shutdown so every request admitted before the freeze finishes, and the dump waits for zero running old web instances; a request that outlives the grace period aborts the
    cutover instead of being ignored, restarting the shared worker, then restoring the old web instances, and lifting the freeze only when both are healthy; only after the web instances are at zero does the shared worker (one `messenger-consume` program that consumes `send-email`, `insert-user-batch` and `domain-events` together) do its final drain, until `insert-user-batch`,
    `domain-events` and `send-email` count zero (visible, in-flight and delayed, on two reads at least 240 s apart) and `failed-domain-events` is reviewed and empty (a buffered registration is saved and acknowledged before those reads can pass), and only then is it stopped and its in-flight jobs finish or are acknowledged, after which the three counts are read once more and, if any
    is above zero, the worker is started again, the drain resumes and the two reads are repeated, so the dump starts only when that post-stop recheck reads zero; `domain-events` is in the gate defensively (it is normally empty today, but its handler would run subscribers that write the user
    store for a queued message or a later async bus); only `notification-events` is empty before the switch alone, with `failed-send-email` and `failed-notification-events` reviewed before it, since it does not write the user store), export, import,
    dual-read and switch runbook with a measured freeze of 15 minutes or less. Rollback to the old store is allowed only while the freeze is held and restarts the shared worker, then the old web instances, before the route goes back (no live application write
    reaches PostgreSQL then, only the migration writes); lifting the freeze after the post-switch
    checks is the point of no return, and later recovery is forward only.
  - Acceptance: rehearsal report
  - Org ref: FR-73
  - Stories: S14.11, S33.12
- **ID:** US-FR-16
  - Requirement: The flag `user-service.k8s-exposure` shall be rehearsed in test from the QA cohort through 100 percent and back to 0 on the caller side.
  - Acceptance: rehearsal record
  - Org ref: FR-75, FR-53
  - Stories: S14.12
- **ID:** US-FR-17
  - Requirement: Dark promotion to prod shall work behind the flag with k6 load and soak within the p95 and memory budgets and positive egress tests under enforced NetworkPolicy, and shall be blocked while the post-deploy gate (US-FR-36) is red or the availability record (US-FR-44) is unsigned.
  - Acceptance: k6 summary; egress test log
  - Org ref: FR-75, NFR-21, NFR-13
  - Stories: S14.13

### 1.2 E33 Doctrine ODM to ORM on PostgreSQL

- **ID:** US-FR-18
  - Requirement: Before any production change, tests shall pin the behaviour of the five League adapters, the eleven repositories' observable semantics (including the passkey, e-mail change and social-unlink repositories) and every atomic guard on the ODM code, and every pinned outcome shall be preserved after the move. There is no exception: OQ-7 was decided as option A (no
    cascade), so the client-removal expectations (B19) stay as observed.
  - Acceptance: pinning suite green on ODM at S33.1 and on ORM at S33.10 (B19 unchanged, OQ-7 option A); a mutated behaviour fails it
  - Org ref: FR-66, R4
  - Stories: S33.1
- **ID:** US-FR-19
  - Requirement: One agreed schema shall map 15 collections and the superclass to tables with keys and index plans; every table that holds per-user data carries the user (or organisation) id as an indexed column that can serve as its distribution key, while each table keeps its own entity primary key; no table is keyed by a customer tenant. Exception, recorded in
    `architecture.md` section 3: the OAuth token tables are keyed by `user_identifier` (the e-mail) and `oauth2_refresh_tokens` has no user column; `auth_refresh_tokens` gets `user_id`.
  - Acceptance: design review; deptrac stays green
  - Org ref: FR-66, NFR-22
  - Stories: S33.2
- **ID:** US-FR-20
  - Requirement: ORM entities, XML mappings and expand-only migrations shall create the schema from a clean database; Domain classes stay annotation-free and Deptrac-clean.
  - Acceptance: migration integration test; migration-lint
  - Org ref: FR-66, FR-43
  - Stories: S33.3
- **ID:** US-FR-21
  - Requirement: The eleven repositories shall be implemented on the ORM behind the unchanged domain interfaces; no raw MongoDB operator shall remain.
  - Acceptance: repository integration tests on PostgreSQL 19; grep gate
  - Org ref: FR-66
  - Stories: S33.4
- **ID:** US-FR-22
  - Requirement: The five League adapters and five custom types shall be ported with identical observable behaviour (refresh-token reuse rejected, `persist_access_token` honoured, pre-save event dispatched, expired-token clearing unlinks refresh tokens, revocation by user and by client).
  - Acceptance: pinning tests preserved (B19 unchanged, OQ-7 option A); Behat OAuth scenarios
  - Org ref: FR-66, FR-65
  - Stories: S33.5
- **ID:** US-FR-23
  - Requirement: Duplicate normalized e-mails shall be rejected by a partial unique index on `users.normalized_email` (non-empty values) and mapped to `DuplicateEmailException` by constraint name.
  - Acceptance: integration tests: second insert rejected; empty values excluded
  - Org ref: FR-66, FR-65
  - Stories: S33.6, S21.2
- **ID:** US-FR-24
  - Requirement: Pending-2FA rows and passkey challenges shall expire without the MongoDB TTL indexes: `consumeIfActive` and the passkey `claimActive` shall keep rejecting expired rows and a scheduled cleanup shall remove dead rows.
  - Acceptance: cleanup test; chart render of the CronJob
  - Org ref: FR-66, FR-65
  - Stories: S33.7, S21.2
- **ID:** US-FR-25
  - Requirement: Single-use and rotate-once guarantees shall be atomic guarded conditional writes (`UPDATE` or `DELETE` with predicates, or `INSERT ... ON CONFLICT DO NOTHING`) with the affected-row count as the result; concurrent callers shall yield exactly one winner. This covers the passkey challenge claim, the passkey credential record update, the e-mail change token
    consumption and the first-wins unlink tombstone.
  - Acceptance: concurrency test with two connections
  - Org ref: FR-66, FR-65
  - Stories: S33.8, S21.3
- **ID:** US-FR-26
  - Requirement: The service shall run safely behind PgBouncer in transaction mode: no session state, no advisory locks, no `SET`, no `LISTEN`, no session-scoped prepared-statement reliance; a static check and a test through the Pooler shall prove it.
  - Acceptance: static-check fixtures; suite through the Pooler
  - Org ref: FR-66, FR-65, FR-14
  - Stories: S33.9, S21.5
- **ID:** US-FR-27
  - Requirement: MongoDB and ODM dependencies, mappings, bundle, services, compose services, make targets and tests shall be removed from production and runtime images, production Composer requirements and the normal CI and compose paths, with gates not lowered; only the legacy-tool allow-list LT-1 to LT-9 of `US-ADR-14` (A1-false export and rehearsal tooling) remains until its
    deletion by the follow-up T14.11.4 after the production switch is recorded or, when A1 is true, after the decommission is recorded.
  - Acceptance: composer gate; `make ci`; allow-list fixtures (a planted reference outside LT-1 to LT-9 fails)
  - Org ref: FR-66
  - Stories: S33.10
- **ID:** US-FR-28
  - Requirement: A one-off export through the ORM mapping and a dual-read verifier (counts, per-record comparison, checksums over the eligible set) shall exist so a live MongoDB-compatible store with all 15 collections can be moved; both apply one eligibility and exclusion policy of four categories: (a) expired or consumed passkey challenges, (b) users with a plaintext 2FA
    secret, (c) every record that depends on an excluded user by logical user id, transitively, through session and the other user-id references, and (d) `ambiguous OAuth identity`. Category (d) applies to every user: user-bound OAuth access tokens and codes and every OAuth refresh token (also one with a null `access_token`) are excluded, because the token identity is an e-mail
    that nothing proves belonged to the same user when it was issued. Client-credentials access tokens, which have no user, are imported, and that grant issues no refresh tokens. The excluded records are counted and verified separately in an exclusion report.
  - Acceptance: fixture store round trip; mutated record reported
  - Org ref: FR-73
  - Stories: S33.11
- **ID:** US-FR-29
  - Requirement: A rehearsal on a restored snapshot copy shall prove counts, indexes and checksums over the eligible set, record the exclusion report and the freeze time; a mismatch shall fail the rehearsal and leave the old store authoritative.
  - Acceptance: rehearsal report (human sign-off)
  - Org ref: FR-73, R36
  - Stories: S33.12

### 1.3 P0 spike slices owned here

| ID       | Requirement                                                                                                                                                                                                                                        | Acceptance                              | Org ref              | Stories |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- | -------------------- | ------- |
| US-FR-30 | A slice branch shall run compose and CI on PostgreSQL 19 and fail if MongoDB is still referenced.                                                                                                                                                  | compose smoke in CI                     | FR-65                | S21.1   |
| US-FR-31 | The slice shall prove the partial unique index and the pending-2FA expiry replacement.                                                                                                                                                             | PHPUnit integration                     | FR-65                | S21.2   |
| US-FR-32 | The slice shall prove `UPDATE ... WHERE guard` conflict detection, two League adapters and the five custom types (round trip and malformed value rejected).                                                                                        | PHPUnit integration; Behat slice        | FR-65                | S21.3   |
| US-FR-33 | The slice shall run prepared statements and the suite through the Pooler in transaction mode and prove the `users` login cannot connect to another database; the API Platform ORM paginator case is recorded as not applicable (`ArrayPaginator`). | slice suite through the Pooler of S25.3 | FR-65, FR-14, NFR-15 | S21.5   |
| US-FR-34 | The slice shall evaluate the PHP OpenFeature provider (native or OFREP): warm-worker evaluation under 50 ms and default-off with the relay down.                                                                                                   | PHPUnit slice; latency sample           | FR-52                | S28.2   |

### 1.4 Parity requirements (org decisions P-D4 to P-D6 and the E36 stories)

These requirements keep or improve every capability of the AWS delivery that the first plan lost. Each traces
to a row of the parity audit (see `epics.md` section 7).

- **ID:** US-FR-35
  - Requirement: The release pipeline shall run the repository's full quality gate on the exact merged commit before any image is built: `make ci-release` (`make start`, the whole of `make ci`, then `git diff --exit-code`) is the `quality_target` of `publish.yml`; the job has no cloud or registry credentials; a caller without the declaration fails `ci.yml`; the quality run id
    is recorded in the release record.
  - Acceptance: a seeded failing commit publishes nothing; Bats check that `ci-release` runs `ci` and the diff check
  - Org ref: FR-81, FR-58
  - Stories: S14.7
- **ID:** US-FR-36
  - Requirement: After every TEST deploy a pre-promotion analysis shall run three Jobs against the deployed release: the `deployed-smoke` Behat suite (registration, sign-in, token refresh, OAuth token, two-factor challenge, password-reset request, sign-out, `/healthz`, `/api/health`), Schemathesis on the live contract (safe operations and negative inputs) and the k6 smoke with
    budgets. The suite shall change only accounts it created and remove them. A red, late or undeclared verify Job shall fail `deploy/verify` and block `deploy/prod`.
  - Acceptance: a seeded fault in the token endpoint fails `deploy/verify`; cleanup test; a chart without Jobs fails the render
  - Org ref: FR-81, FR-92
  - Stories: S14.14
- **ID:** US-FR-37
  - Requirement: In prod a read-only post-sync smoke (GET only) and the one-per-minute probes shall run as a canary analysis step, and a failure shall abort the canary and roll back. A nightly lane shall run the full deployed suites against TEST and open or update one issue on failure. Every lane that ran before (full Behat, `make ci`, the nightly `make load-tests`, memory,
    cache-performance, Schemathesis, mutation) shall stay binding, and no deployed subset replaces one.
  - Acceptance: a broken marker fixture aborts and rolls back; `check-gate-lanes` fails when a lane is removed
  - Org ref: FR-81, NFR-33
  - Stories: S14.14, S14.9
- **ID:** US-FR-38
  - Requirement: Promotion of user-service to prod shall wait for a required reviewer, other than the dispatcher, on the `prod` environment; the expedited path keeps the reviewer and records actor, reason and commit.
  - Acceptance: workflow test: promotion waits; other services stay automatic
  - Org ref: FR-88
  - Stories: S14.7
- **ID:** US-FR-39
  - Requirement: user-service shall ship a Perses dashboard (request rate, errors, p95, sign-in outcomes, lockouts, outbox lag, consumer lag, mail backlog, pool saturation, worker restarts), alert rules with a runbook link (sign-in failure, token latency, 5xx, outbox age, consumer lag, mail backlog, worker heartbeat, key-material readiness), an availability SLO for sign-in and
    registration with multi-window burn-rate rules, and an incident runbook. A severity-1 alert shall reach Slack and open a GitHub issue.
  - Acceptance: rule unit tests; docs check; stub webhook receiver test
  - Org ref: FR-85, FR-92
  - Stories: S14.15, S14.4
- **ID:** US-FR-40
  - Requirement: When Valkey is unreachable, sign-in shall fail closed (503 with `Retry-After`, no session, no skipped lockout check); after a loss the counters shall restart empty without error. The client shall connect with TLS and AUTH as an ACL user.
  - Acceptance: Behat scenarios; wrong-password and plain-connection refusal tests
  - Org ref: FR-92
  - Stories: S14.16
- **ID:** US-FR-41
  - Requirement: Dead-letter topics shall keep records at least 14 days (the retention of today's SQS failure queues), every dead-lettered record shall carry its error, a redrive command shall reprocess a dead-lettered record once, a consumer-lag alert shall fire, and a 15 minute broker outage shall not fail a registration or lose an event.
  - Acceptance: helm-unittest on topic retention; integration tests with the broker
  - Org ref: FR-92, FR-58
  - Stories: S14.17, S14.3
- **ID:** US-FR-42
  - Requirement: Sign-in, failed sign-in, lockout, token refresh and reuse, two-factor results, recovery-code use, password reset and session revocation shall write structured audit lines (`audit_event=auth.*`, user id or the hash of an unknown e-mail, source address, event id and event type, trace id, no password, token or e-mail) on a separate log channel that Vector ships to
    the 400-day archive.
  - Acceptance: unit, Behat and redaction tests; archive count check (org)
  - Org ref: FR-84, FR-92
  - Stories: S14.18
- **ID:** US-FR-43
  - Requirement: Every application secret shall have an owner, a rotation interval and a last-rotated date in a register in git; the platform alert fires 30 days before expiry; the SMTP credentials and the Valkey ACL password shall rotate in TEST without a failed request.
  - Acceptance: register check of S36.36; rehearsal record
  - Org ref: FR-89
  - Stories: S14.10
- **ID:** US-FR-44
  - Requirement: The recovery record for user-service shall list measured RTO and RPO (database restore, outbox replay by `app:replay-outbox` within the published-row retention of `OUTBOX_PUBLISHED_RETENTION_DAYS`, sealed-key availability) beside today's values; dark promotion and every flag step above 5 percent shall wait for the owner's signature.
  - Acceptance: `flags-lint` fixture with and without the record; record review
  - Org ref: FR-90, NFR-33
  - Stories: S14.13, S14.12
- **ID:** US-FR-45
  - Requirement: Service pull requests shall show the rendered manifest diff and install the chart in an ephemeral k3d cluster. The chart shall hold no stateful object (PostgreSQL, Valkey and Kafka state belong to the platform, which carries `Prune=false,Delete=false`). No pull-request preview environment exists for user-service (P-D2 covers crm and website).
  - Acceptance: chart test; workflow run
  - Org ref: FR-88, FR-86
  - Stories: S14.7

## 2. Non-functional requirements

- **ID:** US-NFR-1
  - Requirement: Quality gates shall not be lowered: unit line coverage 100 percent, Infection MSI and covered MSI 100, PHPInsights quality 100, architecture 100, style 100, complexity at least 94, Deptrac 0 violations with `--fail-on-uncovered`, Psalm 0 errors, Psalm security clean.
  - Measure: `make ci`
  - Org ref: NFR-29
- **ID:** US-NFR-2
  - Requirement: Behaviour parity: no change to REST, GraphQL, OAuth, token, session, 2FA or error contracts.
  - Measure: `openapi-diff`, GraphQL inspector, Schemathesis, pinning suite
  - Org ref: FR-66, R4
- **ID:** US-NFR-3
  - Requirement: Zero-downtime releases: canary with `maxUnavailable: 0`, expand-only migrations, N and N-1 compatible schema, SIGTERM drain longer than `preStop` plus endpoint removal, FrankenPHP worker graceful shutdown.
  - Measure: rolling-restart-under-load test; migration-lint
  - Org ref: NFR-5, FR-43
- **ID:** US-NFR-4
  - Requirement: Data isolation: the `users` database and login are used only by user-service; no cross-database access.
  - Measure: S21.5 isolation test; NetworkPolicy test
  - Org ref: NFR-15
- **ID:** US-NFR-5
  - Requirement: Supply chain: image referenced by digest, multi-arch (amd64 and arm64), signed by the approved identity, SBOM attested, base images pinned by digest.
  - Measure: publish workflow run; admission fixture
  - Org ref: NFR-11, NFR-25, FR-35, FR-39
- **ID:** US-NFR-6
  - Requirement: Secrets: no plaintext secret in git or image, no static AWS credentials, sealed per environment.
  - Measure: secret scan; image test
  - Org ref: NFR-12, NFR-16
- **ID:** US-NFR-7
  - Requirement: Hardening: non-root, read-only root, Pod Security `restricted`, default-deny NetworkPolicy with positive egress tests (PostgreSQL via Pooler for the runtime and the `-rw` service for the migrate Job, Valkey, Kafka, SMTP 587, the avatar object store and OAuth provider hosts 443, relay proxy).
  - Measure: admission fixtures; egress tests
  - Org ref: NFR-13, NFR-14
- **ID:** US-NFR-8
  - Requirement: Observability: Prometheus `/metrics`, JSON logs on stdout, no PII in logs or metric labels, trace id on every line, alerts open an issue and post to Slack (P-D4); a missing signal is not success.
  - Measure: tests and PrometheusRule fixtures
  - Org ref: NFR-26, NFR-27
- **ID:** US-NFR-9
  - Requirement: Performance and capacity: p95 budget stored in `PrometheusRule` after P2 capacity data; memory request within the node budget; FrankenPHP worker memory tests stay green with the ORM (identity map reset per request).
  - Measure: k6; `make memory-tests`; soak
  - Org ref: NFR-21, NFR-19
- **ID:** US-NFR-10
  - Requirement: Portability: no AWS SDK (the avatar store uses `async-aws/s3`, OQ-8 open pending org confirmation), no ECR reference, mail by SMTP, runs on any conformant cluster and in k3d.
  - Measure: composer and grep gates; Tilt up
  - Org ref: NFR-24
- **ID:** US-NFR-11
  - Requirement: Security non-regression: Argon2id recovery codes, hashed reset and refresh tokens (the token tables keep only the hash; the one exception is the encrypted mail-intent payload of US-FR-5, which holds the raw token until the mark or the purge, or on an unacknowledged `rcpt_breaker_exhausted` row at most until the longest token lifetime, after which the purge clears it), 2FA secret
    encryption and constant-time comparisons are untouched; no PII in `user.events.v1` beyond the agreed fields.
  - Measure: existing security specs' tests stay green; event schema test
  - Org ref: NFR-26
- **ID:** US-NFR-12
  - Requirement: Reversibility and governance: every ownership-changing or freeze step is human-only and recorded; the old store stays snapshotted until a human tears it down.
  - Measure: rehearsal and runbook records
  - Org ref: NFR-17, FR-73
- **ID:** US-NFR-13
  - Requirement: Shard-ready design: every tenant-scoped table carries the user or organisation id as its distribution (shard) key column, indexed (alone or as the leading column of a composite index) so that rows can be co-located by it, while primary keys stay the entity ids; no table is keyed by a customer tenant. The OAuth token tables are the recorded exception of US-FR-19
    (`architecture.md` section 3): they are keyed by `user_identifier`, the e-mail, and `oauth2_refresh_tokens` has no user column.
  - Measure: design review
  - Org ref: NFR-22
- **ID:** US-NFR-14
  - Requirement: Repository governance: make targets only; commit and PR titles `type(#issue): subject`; protected config changed only by a maintainer under the approval label; hooks never bypassed.
  - Measure: CI, hooks
  - Org ref: NFR-29, NFR-17
- **ID:** US-NFR-15
  - Requirement: No weaker test gate: every suite that the AWS-era pipeline ran (`make ci` and `git diff --exit-code` on the SHA before publish, the pull-request lanes, the nightly full load test) keeps a binding lane, and a deployed subset never replaces its full suite.
  - Measure: `check-gate-lanes`; the test-gate map in `epics.md`
  - Org ref: NFR-33, FR-81
- **ID:** US-NFR-16
  - Requirement: Parity traceability: every audit row that is weaker or a gap maps to a story, a task or an accepted residual signed by the owner.
  - Measure: trace table of `epics.md` section 7
  - Org ref: NFR-33
- **ID:** US-NFR-17
  - Requirement: Retention and audit: authentication audit lines are kept 400 days in locked storage, the hot log store keeps 3 days, and older lines are found through the archive runbook.
  - Measure: archive count check (org S36.15)
  - Org ref: NFR-34
- **ID:** US-NFR-18
  - Requirement: Operability parity: every alert has a runbook link and reaches Slack and GitHub; dashboards are code in git; operators keep service and database views.
  - Measure: rule tests; docs check
  - Org ref: FR-85

## 3. Traceability to org requirements

| Org requirement                                            | Repo requirements                                          |
| ---------------------------------------------------------- | ---------------------------------------------------------- |
| FR-52 flags                                                | US-FR-10, US-FR-34                                         |
| FR-53 exposure ladder and guardrails                       | US-FR-16                                                   |
| FR-54 external probes and EMF removal                      | US-FR-7, US-FR-9                                           |
| FR-81 three test-gate layers                               | US-FR-35, US-FR-36, US-FR-37, US-NFR-15                    |
| FR-84 log archive and audit trail                          | US-FR-42                                                   |
| FR-85 Slack, Perses, alert parity                          | US-FR-39, US-NFR-18                                        |
| FR-86 service pull-request preview and ephemeral cluster   | US-FR-45                                                   |
| FR-88 reviewer gate, rendered diff, stateful safety        | US-FR-38, US-FR-45                                         |
| FR-89 secret rotation cadence                              | US-FR-43                                                   |
| FR-90 availability and recovery record                     | US-FR-44                                                   |
| FR-92 backend parity (gate, dashboard, Valkey, DLQ, audit) | US-FR-36, US-FR-39, US-FR-40, US-FR-41, US-FR-42           |
| NFR-33 no weaker test gate, parity traceability            | US-FR-37, US-FR-44, US-NFR-15, US-NFR-16                   |
| NFR-34 retention and audit                                 | US-NFR-17                                                  |
| FR-58 user-service P3 scope                                | US-FR-1 to US-FR-14, US-FR-35, US-FR-41                    |
| FR-65 spike E21                                            | US-FR-22 to US-FR-26 and US-FR-30 to US-FR-33              |
| FR-66 ORM move                                             | US-FR-13, US-FR-18 to US-FR-27, US-NFR-2                   |
| FR-73 A1-false data move                                   | US-FR-4, US-FR-14, US-FR-15, US-FR-28, US-FR-29, US-NFR-12 |
| FR-75 exposure ladder                                      | US-FR-16, US-FR-17                                         |
| NFR-21 performance budget                                  | US-FR-17, US-NFR-9                                         |
| NFR-5, 11, 12, 13, 14, 15, 17, 19, 22, 24, 25, 26, 27, 29  | US-NFR-1 to US-NFR-14 as mapped above                      |
| NFR-28 layout and thin charts                              | US-FR-11                                                   |

Org FR-35, FR-39, FR-40, FR-41, FR-43, FR-45 and FR-32 are platform requirements that this repository
only consumes; they are listed as references in the rows above and are not re-specified here.

## 4. Out of scope and deferred

See `product-brief.md` section 4. Deferred by the org plan: automation of the expedited promotion path, the
24-hour `schema-change` soak label, the Kafka Connect S3 sink, A/B analysis. Not planned for this service: a
pager beyond Slack and the GitHub issue (P-D4), pull-request previews (P-D2), an authenticated synthetic sign-in
probe in prod, and bounce and complaint handling for mail (absent today).

## 5. Open questions

Cursor note (org OQ-3, not the repo OQ-3 on foreign keys): a malformed cursor on the `UserCollectionProvider` GraphQL cursor collection never returns a 500. S33.1 observes today's response and the ORM provider of S33.4 keeps it (US-NFR-2); changing it to the org OQ-3 400 rule, which is a core-service decision, would be a contract change that needs an owner-confirmed exception.

OQ-1 to OQ-12 in `product-brief.md` section 8. Each has a default, none blocks planning; OQ-7 is decided (2026-12-06, option A, no cascade); OQ-8 is open pending org confirmation (the plan uses `async-aws/s3`); OQ-9 before S14.15, OQ-10 before the first prod promotion and OQ-11 before S14.18 reaches prod.
