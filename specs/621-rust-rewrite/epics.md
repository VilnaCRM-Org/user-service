# Epics and stories: user-service in Rust (#621)

Every story leaves the workspace compiling with its own code at 100 % line and function coverage. Every story's last criterion, written "DoD", means: **Given** the story's change, **When** the DB-free targets `make.format`, `make.lint_code`, `make.unit_tests`, `make.architecture`, `make.complexity` run in the agent and the serialized verify step runs `make.integration_tests`, `make.tests_with_coverage` and `make.e2e_tests`, **Then** all pass, `make.tests_with_coverage` reports 100 % lines and functions, and the story's test map from the PHPUnit classes of its area under `legacy/php/tests/` to the Rust tests is in the commit body. **Owns** lists the paths the story creates or fills; it may add one registration line to a slot file of story 1.5. The bootstrap commit (the derived template tree imported and the PHP tree moved to `legacy/php/`) precedes story 1.1 and is made by the orchestrator.

## Epic 1: Foundation and protected configuration

The Rust workspace, its two identity contexts, the one protected configuration change, the shared kernel, the composition root with a slot per feature area, the compose stack and the test kit. After this epic most stories can run in parallel.

### Story 1.1: Scaffold identity/user

As a maintainer, I want the `identity/user` bounded context scaffolded, so that the user features have their three crates.

**Owns:** `crates/identity/user/**`, its `[workspace].members` and `[workspace.dependencies]` lines, its `workspace.dsl` components, `tests/support/src/user.rs`.

**Acceptance Criteria:**
- **Given** the bootstrap commit, **When** C1 runs `make new-context group=identity context=user`, **Then** three crates exist under `crates/identity/user/` with three sorted members and `make architecture` and `make check-crate-isolation` pass.
- **Given** the new crates, **When** C2 adds three components and their relationships to `workspace.dsl`, **Then** `make validate-architecture-model` passes.
- **Given** the crates depend on each other, **When** C3 adds the path entries at first use, **Then** `make check-security` and `make unused-dependencies` pass.
- **Given** C4 to C7, **When** the domain error enum, the application `command/`, `query/`, `subscriber/`, `error.rs`, `http.rs`, `graphql.rs`, the infrastructure `persistence.rs` with `tests/integration/{main,repository,migration}.rs` and the test-support fakes with `new()` and `failing()` exist, **Then** `make static-analysis`, `make complexity` and `make.tests_with_coverage` pass.
- **Given** the context has no table yet, **When** C8 is evaluated, **Then** it is recorded `N/A: C8 tables arrive with stories 3.3 and later`.
- **Given** C9 to C11, **When** the composition root wires the empty context, the snapshots are regenerated and `docs/architecture.md` lists the context, **Then** `make.tests_with_coverage`, `make.e2e_tests`, `make validate-contract-snapshots` and `make docs-check` pass.
- **Given** C1 to C11 are done, **When** C12 runs the six context stages and `make validate-configuration base_ref=origin/main CONFIG_CHANGE_APPROVED=`, **Then** every stage passes except the contract diffs against `main`, which are reported (Constraints), and 0 protected files changed.

**Depends on:** none

### Story 1.2: Scaffold identity/oauth

As a maintainer, I want the `identity/oauth` bounded context scaffolded, so that the OAuth 2 server has its three crates.

**Owns:** `crates/identity/oauth/**`, its `[workspace].members` and `[workspace.dependencies]` lines, its `workspace.dsl` components, `tests/support/src/oauth.rs`.

**Acceptance Criteria:**
- **Given** the bootstrap commit, **When** C1 runs `make new-context group=identity context=oauth`, **Then** three crates exist under `crates/identity/oauth/` and `make architecture` and `make check-crate-isolation` pass.
- **Given** the new crates, **When** C2 adds the components and relationships to `workspace.dsl`, **Then** `make validate-architecture-model` passes.
- **Given** C3, **When** the path entries are added at first use, **Then** `make check-security` and `make unused-dependencies` pass.
- **Given** C4 to C7, **When** the domain error enum, the application modules, `persistence.rs` with its integration test files and the fakes exist, **Then** `make static-analysis`, `make complexity` and `make.tests_with_coverage` pass.
- **Given** the context has no table yet, **When** C8 is evaluated, **Then** it is recorded `N/A: C8 tables arrive with story 5.1`.
- **Given** C9 to C11, **When** the composition root wires the context and the docs list it, **Then** `make.e2e_tests`, `make validate-contract-snapshots` and `make docs-check` pass.
- **Given** C1 to C11 are done, **When** C12 runs the six context stages and the closing configuration check, **Then** every stage passes except the reported contract diffs, and 0 protected files changed.

**Depends on:** none

### Story 1.3: Protected configuration change set

As a maintainer, I want every protected configuration change of the rewrite in one labelled commit, so that later stories stay inside the gates.

**Owns:** `rust-toolchain.toml`, `architecture.toml`, `deny.toml`, `.cargo/config.toml`, `.cargo/mutants.toml`, `.config/nextest.toml`, `.prettierignore`, `_typos.toml`, `.yamllint.yml`, `.markdownlint-cli2.yaml`, `.gitleaksignore`, `Dockerfile` builder tag, `[workspace.package] rust-version`.

**Acceptance Criteria:**
- **Given** the template toolchain 1.99.1, **When** the channel becomes 1.100.1 in `rust-toolchain.toml`, `rust-version` and the builder image tag, **Then** `make validate-manifest` passes (rule G31).
- **Given** the crates of `## Tech Stack`, **When** each is added to the `external` allow-list of the one layer that uses it (domain stays `async-trait`, `thiserror`, `uuid`) and `[contexts]` keeps `health-check = ["shared"]` only (a context may use itself and `shared` without an entry; the check accepts no other target), **Then** `make architecture` passes; the `aws-config` and `aws-sdk-sqs` entries stay until story 16.6, because the protected file changes only in the labelled stories.
- **Given** webauthn-rs is MPL-2.0, **When** `deny.toml` gets a crate-scoped licence exception for `webauthn-rs`, `webauthn-rs-core`, `webauthn-rs-proto`, `webauthn-attestation-ca` and `crypto-glue` with the reason, **Then** `make check-security` passes and no other MPL crate is allowed.
- **Given** the PHP tree under `legacy/php/`, **When** the lint ignore files exclude `legacy/`, **Then** `make lint-repo` and `make secrets-scan` no longer scan it.
- **Given** the larger code base, **When** the mutation shard size and nextest timeouts are set for it, **Then** `make mutation-tests-diff` still fails on any surviving or timed-out mutant (no threshold lowered); since 2026-12-20 the target is on demand and scheduled, not a stage of `make ci`.
- **Given** the commit, **When** `make validate-configuration base_ref=origin/main CONFIG_CHANGE_APPROVED=1` runs with the `approved-config-change` label on the PR, **Then** it passes and every quality bar is equal or tighter.

**Depends on:** none

### Story 1.4: Shared kernel primitives

As a developer, I want the shared domain primitives, so that every context uses one clock, one id scheme, one e-mail normalisation and one event identity.

**Owns:** `crates/shared/domain/src/{clock,id,email,event,error}.rs` and their tests, `tests/support/src/{clock,id}.rs`.

**Acceptance Criteria:**
- **Given** an e-mail with spaces and capitals, **When** `NormalizedEmail` is built, **Then** it is the trimmed lower-case form and an invalid address is rejected before normalisation.
- **Given** a fake clock, **When** a test advances it by N minutes, **Then** every component that reads time through `Clock` sees the new time.
- **Given** a domain event, **When** it is created, **Then** it carries `event_id`, `event_type` and `occurred_at`, and two events of one command may share an `event_id` with different types.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.3

### Story 1.5: Composition root, configuration catalogue and feature slots

As a developer, I want the composition root skeleton with every configuration variable and one slot per feature area, so that feature stories fill their own files without colliding.

**Owns:** `crates/service/src/{config,cli,command,bootstrap}/**`, `crates/service/src/http/slots.rs`, `crates/service/src/graphql/slots.rs`, `docs/environment.md`, `.env`, `.env.test`.

**Acceptance Criteria:**
- **Given** the template's example context and AWS wiring, **When** they are removed from `crates/service`, `tests/support` and the e2e steps, **Then** no `some-module`, `aws` or `sqs` symbol remains in Rust code.
- **Given** the PHP variable list (application, database, Valkey, auth, tokens, social, passkey, avatars, mail, Kafka, flags, limits, gateway trust), **When** `service check-config` runs, **Then** every variable is parsed with its PHP default, documented in `docs/environment.md`, and a config test asserts each default.
- **Given** `APP_ENV=prod`, **When** a secret is empty or equals a committed development value, or `FRONTEND_BASE_URL` is missing, not `https` or has a path, **Then** the service refuses to start with a message naming the variable and no secret value.
- **Given** the subcommands of the architecture, **When** `service --help` runs, **Then** each is listed and each unimplemented one exits with a clear "not wired yet" error covered by a test.
- **Given** the feature areas (auth, users, two-factor, profile, reset, passkeys, social, avatars, oauth), **When** the router and the GraphQL schema are built, **Then** each area's slot contributes its routes and objects, empty for now.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.1, 1.2, 1.3, 1.4

### Story 1.6: Compose stack and environment files

As a developer, I want the local stack of the new platform, so that integration and e2e tests run against the real services.

**Owns:** `docker-compose*.yml`, `scripts/compose/` (service-owned), `deploy/kafka/topics.yaml` (topic list: the compose service `kafka-init` creates it for the local broker; the chart renders no topic Job, the platform creates the topics and runs Kafka without Strimzi).

**Acceptance Criteria:**
- **Given** the template compose file, **When** LocalStack is removed and `postgres:19`, a PgBouncer in transaction mode (profile `pooler`), Valkey, Kafka with a topic-init service (`user.events.v1`, its `.retry` and `.dlq` with retention ≥ 14 days, `notifications`), Mailpit, MinIO with an `avatars` bucket and the GO Feature Flag relay are added, **Then** `make start` brings every service to healthy.
- **Given** the stack, **When** `make.setup_test_db` runs, **Then** the test database is created and migrated, and the `users` login cannot open another database.
- **Given** the repository, **When** a search for `localstack`, `sqs`, `aws_` and `mongodb` runs over compose and env files, **Then** it finds nothing.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.3

### Story 1.7: Test-support kit and cucumber harness

As a developer, I want the fakes and the e2e world, so that the PHP feature files run in the Rust harness.

**Owns:** `tests/support/src/{kv,bus,mailer,object_store,provider,flags,log}.rs`, `tests/e2e/{main.rs,world.rs,steps.rs}`, `tests/e2e/steps/{http,common}.rs`, `tests/e2e/enabled-features.txt`, `features/{api_docs,graphql,http_errors}.feature`.

**Acceptance Criteria:**
- **Given** the ports of the architecture, **When** the fakes are built, **Then** each has `new()` and `failing()`, the key-value fake expires keys by the fake clock, and the mailer fake captures messages so a step can read a token from them.
- **Given** a scenario, **When** it starts, **Then** it gets a fresh database from `MIGRATOR`, a fresh fake clock and fresh fakes, and the step "`:minutes minutes have passed`" advances the clock.
- **Given** the generic steps of the PHP contexts (requests with "is send to", status, header, body contains and not contains, JSON path, cookie, authenticated user), **When** the steps are written in the PHP wording, **Then** they match the step text of the 36 feature files.
- **Given** `tests/e2e/enabled-features.txt`, **When** `make.e2e_tests` runs, **Then** only the listed files run, any skipped step fails, and the count of PHP files not yet enabled is printed.
- **Given** the template features, **When** the example feature is deleted and `api_docs`, `graphql` and `http_errors` are rewritten against `/api/docs`, `/api/graphql`, `/api/users` and `/healthz`, **Then** they pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 1.6

## Epic 2: Platform adapters

The shared infrastructure every feature uses: PostgreSQL, outbox, consumers, Valkey, localisation, mail, storage, flags, telemetry, the REST and GraphQL platform, the rate limiter and health.

### Story 2.1: PostgreSQL pool, migrations and pooler safety

As an operator, I want a pooler-safe database layer with expand-only migrations, so that the service runs behind PgBouncer in transaction mode.

**Owns:** `crates/shared/infrastructure/src/persistence/{pool,unit_of_work,migrator}.rs`, `crates/service/src/command/migrate.rs`, `make/service.mk` targets `pooler-safety` and `migration-lint`, `scripts/service/`.

**Acceptance Criteria:**
- **Given** the pool, **When** it connects, **Then** the statement cache has the capacity of `DATABASE_STATEMENT_CACHE_CAPACITY` (0 is refused when the URL goes through the pooler), which requires PgBouncer 1.21 or later with `max_prepared_statements` at least that capacity, and the integration suite passes through the compose PgBouncer profile.
- **Given** code or a migration containing `SET`, `RESET`, an advisory lock, `LISTEN`, `NOTIFY`, `PREPARE`, `DEALLOCATE`, `DECLARE CURSOR`, a temporary table or a `search_path` change, **When** `make pooler-safety` runs, **Then** it fails naming the file and line.
- **Given** a migration that drops, renames, narrows a type or adds NOT NULL without a default, **When** `make migration-lint` runs, **Then** it fails.
- **Given** `DATABASE_MIGRATION_URL`, **When** `service migrate` runs, **Then** it migrates through that URL and refuses a URL whose host is the pooler service.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 1.6

### Story 2.2: Transactional outbox and event envelopes

As another service, I want account events on Kafka exactly as the contract says, so that no event is lost or malformed.

**Owns:** `crates/shared/application/src/outbox/**`, `crates/shared/infrastructure/src/{persistence/outbox.rs,kafka/producer.rs}`, `crates/service/src/command/{outbox_relay,replay_outbox}.rs`, migration `20270202000000_create_outbox_messages`.

**Acceptance Criteria:**
- **Given** a unit of work that saves an aggregate and its events, **When** it commits, **Then** the outbox rows exist in the same transaction, and on rollback none exist.
- **Given** pending rows, **When** `service outbox-relay` runs, **Then** each is published at least once with the idempotent producer and `acks=all`, key = user id, envelope `id` (UUID v7), `type`, `occurredAt`, `data`, and a contract test pins the JSON with no e-mail or token field.
- **Given** a `notifications` record, **When** it is built, **Then** its `id` is the UUID v5 of event id and type and a record above 64 KiB is rejected.
- **Given** the broker is down, **When** the relay runs, **Then** rows stay pending, `user_service_outbox_publish_failures_total` grows, and the rows are published after recovery; `service replay-outbox --from --to` republishes published rows.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.1

### Story 2.3: Idempotent consumers, retry, dead-letter and redrive

As an operator, I want consumers that apply each event once and park poison messages, so that retries never duplicate side effects.

**Owns:** `crates/shared/application/src/consumer/**`, `crates/shared/infrastructure/src/{persistence/processed_messages.rs,kafka/consumer.rs,kafka/redrive.rs}`, `crates/service/src/command/{consume,redrive}.rs`, migration `20270203000000_create_processed_messages`.

**Acceptance Criteria:**
- **Given** a handler, **When** the same `(event_id, event_type)` is delivered twice, **Then** its side effect happens once, and two events with one `event_id` and different types are both applied.
- **Given** a handler that fails, **When** retries are exhausted, **Then** the message goes to `<topic>.dlq` with `x-error-class`, a scrubbed `x-error-message` and `x-attempts`.
- **Given** messages in the DLQ, **When** `service redrive --topic --limit --dry-run` runs, **Then** it lists them, and without `--dry-run` republishes them with the same `event_id` and `event_type`.
- **Given** the consume loop, **When** it polls, **Then** it touches a heartbeat file, and `service healthcheck --worker` fails when the file is older than the limit.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.2

### Story 2.4: Valkey adapter and key-value ports

As a developer, I want one Valkey adapter with atomic primitives and a declared fail mode, so that lockout, limits, social state and the cache share correct semantics.

**Owns:** `crates/shared/application/src/kv/**`, `crates/shared/infrastructure/src/valkey/**`.

**Acceptance Criteria:**
- **Given** the adapter, **When** it connects, **Then** it uses TLS and an ACL user when configured, follows Sentinel in prod, and applies the connect and command timeouts.
- **Given** concurrent callers, **When** the atomic increment-with-window script runs, **Then** one round trip returns the new count and the window expiry, and set-NX never refreshes an existing TTL.
- **Given** Valkey is unreachable, **When** a fail-closed caller uses the port, **Then** it gets a `Unavailable { retry_after }` error, and a fail-open caller gets a miss and a warning log.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 1.6

### Story 2.5: Localisation catalogue and negotiation

As a user, I want messages in my language, so that errors and e-mails read as before.

**Owns:** `crates/shared/application/src/i18n/**`, `crates/shared/infrastructure/src/i18n/**` with `resources/{en,uk}/{messages,validators}.json`.

**Acceptance Criteria:**
- **Given** the four PHP catalogues, **When** they are converted, **Then** the JSON resources hold the same keys and texts, checked by a test against a committed key list.
- **Given** `Accept-Language: uk-UA,uk;q=0.9,en;q=0.8`, **When** a request is served, **Then** Ukrainian is chosen and `Content-Language: uk` is set; an unsupported language falls back to English.
- **Given** `batch.too_large` with `max = 100`, **When** it is formatted in en and uk, **Then** the ICU plural gives the PHP text.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5

### Story 2.6: SMTP mail with durable delivery intent

As a user, I want every confirmation, reset and notice mail delivered once, so that links arrive even when the worker restarts.

**Owns:** `crates/shared/application/src/mail/**`, `crates/shared/infrastructure/src/mail/**` with the three templates, `crates/service/src/command/mail_relay.rs`, migration `20270206000000_create_mail_deliveries`.

**Acceptance Criteria:**
- **Given** a token transaction, **When** it writes a mail intent, **Then** a `mail_deliveries` row exists with the encrypted payload (AES-256-GCM, key-id prefix) and the unique key (event, type, subscriber, role).
- **Given** a pending row whose token is gone, used, replaced or expired, **When** `mail-relay` claims it, **Then** it ends `skipped` and no mail is sent.
- **Given** a worker that stalls after claiming a row, **When** another worker takes over after the lease, **Then** exactly one mail with the deterministic `Message-ID` reaches Mailpit and the stale worker's write is fenced out.
- **Given** SMTP answers, **When** delivery fails, **Then** the row records one of `permanent_rejection`, `message_rejected`, `max_attempts`, `lease_expired`, `rcpt_breaker_exhausted`.
- **Given** the templates, **When** they render in en and uk, **Then** subject and body match the PHP texts, including "Welcome1".
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.1, 2.5

### Story 2.7: Object storage adapter

As an operator, I want avatars on an S3-compatible store without AWS crates, so that Cloudflare R2 works and local runs use the filesystem.

**Owns:** `crates/shared/application/src/storage/**`, `crates/shared/infrastructure/src/storage/**`.

**Acceptance Criteria:**
- **Given** `AVATAR_STORAGE_DRIVER=s3` with an endpoint, region `auto` and a token, **When** an object is put, **Then** it lands in MinIO with `image/webp`, `public, max-age=86400, immutable` and `inline; filename="avatar.webp"`, under the optional prefix.
- **Given** `AVATAR_STORAGE_DRIVER=local`, **When** an object is put and read, **Then** it is stored under the configured directory.
- **Given** the store fails, **When** a caller uses the port, **Then** it gets a storage error that maps to 503.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 1.6

### Story 2.8: Feature flags over OFREP

As an operator, I want flags evaluated against GO Feature Flag with safe defaults, so that a relay outage never breaks a request.

**Owns:** `crates/shared/application/src/flags/**`, `crates/shared/infrastructure/src/flags/**`.

**Acceptance Criteria:**
- **Given** the relay answers, **When** a flag is evaluated, **Then** its value is returned and memoised for the request.
- **Given** the relay is down or slower than 200 ms, **When** a flag is evaluated, **Then** the code default (off) is returned and no error reaches the request.
- **Given** the flag keys, **When** the code is compiled, **Then** each key is a constant with a default.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 1.6

### Story 2.9: Metrics, logs and the audit channel

As an on-call engineer, I want Prometheus metrics, JSON logs without PII and a separate audit channel, so that I can operate the service safely.

**Owns:** `crates/shared/application/src/{audit,metrics}/**`, `crates/shared/infrastructure/src/telemetry/**`, `crates/service/src/telemetry.rs`, `make/service.mk` target `no-emf`.

**Acceptance Criteria:**
- **Given** the management listener on 9090, **When** `/metrics` is read, **Then** the metric catalogue of FR-18 is exposed in Prometheus text with bounded labels, and the route is absent from port 8080 and from the OpenAPI snapshot.
- **Given** a request with `traceparent`, **When** it logs, **Then** every line is JSON with its `trace_id`, and values under `email`, `password`, `token`, `code`, `secret`, `authorization` are scrubbed.
- **Given** an audit event, **When** it is written, **Then** it goes to the `auth_audit` channel with only the allow-listed fields, and an unknown account is recorded by the salted SHA-256 of its e-mail.
- **Given** the repository, **When** `make no-emf` runs, **Then** it fails on an EMF or CloudWatch string.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5

### Story 2.10: REST platform layer

As an API client, I want the PHP request pipeline, errors and headers, so that every endpoint behaves the same before its handler runs.

**Owns:** `crates/shared/application/src/http/**`, `crates/service/src/http/{pipeline,headers,cors,problem}.rs`.

**Acceptance Criteria:**
- **Given** a body above 65,536 bytes (avatar upload: the avatar limit plus 1 MiB), **When** it is sent, **Then** the answer is 413 problem "Request body too large." by `Content-Length` or by the read body.
- **Given** any response, **When** it leaves, **Then** it carries the PHP security headers, no `Server` header, and `Cache-Control: no-store` without ETag and Last-Modified, except a successful avatar serve.
- **Given** a known path with another method, a malformed UUID under `/api/users/`, an unsupported content type or malformed JSON, **When** it is sent, **Then** the answer is 405 with `Allow`, 404 `/errors/404`, 415 or 400 "Invalid JSON body." as problem documents.
- **Given** a domain error, **When** it is rendered, **Then** the status follows the PHP mapping table, the title and detail are translated, and upstream text never appears in `detail`.
- **Given** a forwarded header, **When** the peer is not a trusted gateway address, **Then** the peer address is the client address and the fallback is counted.
- **Given** CORS settings, **When** an allowed or unlisted origin sends a preflight or request, **Then** only the allowed origin gets the PHP CORS headers with credentials.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 2.5, 2.9

### Story 2.11: GraphQL platform layer

As an API client, I want the GraphQL endpoint to behave like API Platform's, so that the schema and errors stay the same.

**Owns:** `crates/shared/application/src/graphql/**`, `crates/service/src/graphql/{handler,schema,artefacts}.rs`.

**Acceptance Criteria:**
- **Given** a JSON-list body, **When** it is posted to `/api/graphql`, **Then** the answer is the 400 `about:blank` batch-rejection document.
- **Given** a query deeper than 20 or more complex than 500, or introspection in prod, **When** it runs, **Then** it is rejected, and no error message contains "Did you mean".
- **Given** the schema, **When** it is exported, **Then** `node`, `Iterable`, `emptyResponse(s)`, `healthCheck(s)`, `authPayload(s)` and their mutations exist as in the PHP snapshot, ids are IRIs, connections use base64 offset cursors, and mutations echo `clientMutationId`.
- **Given** a domain or validation error, **When** it is returned, **Then** `errors[0]` carries the translated message and `extensions.code` and `extensions.status` as in PHP (`VALIDATION_FAILED` for validation).
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 2.5, 2.10

### Story 2.12: Rate-limiter engine

As an operator, I want the 29 PHP limiters with shared REST and GraphQL budgets, so that throttling behaves as before.

**Owns:** `crates/shared/application/src/rate_limit/**`, `crates/shared/infrastructure/src/rate_limit/**`, `crates/service/src/http/rate_limit.rs`.

**Acceptance Criteria:**
- **Given** the limiter table (names, env variables, defaults, keys, routes and GraphQL mutations), **When** the catalogue is built, **Then** each limiter has its PHP name, `*_RATE_LIMIT_MAX_REQUESTS` and `*_INTERVAL`, and a test compares the table with the inventory.
- **Given** a token bucket of N per interval, **When** N+1 requests arrive, **Then** the last answers 429 problem "Rate limit exceeded. Please try again later." with `Retry-After` and no `X-RateLimit-*` header, and the bucket refills continuously by the clock.
- **Given** a GraphQL document with aliases and several mutation root fields, **When** it is inspected, **Then** each invocation consumes its limiters, and endpoint limiters are consumed before the global one even when a later one rejects.
- **Given** Valkey is unreachable, **When** a limited request arrives, **Then** it answers 503 with `Retry-After`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.4, 2.10, 2.11

### Story 2.13: Liveness and readiness

As the platform, I want honest probes, so that a pod with a broken dependency leaves the load balancer but is not restarted.

**Owns:** `crates/internal/health-check/**`, `crates/service/src/command/healthcheck.rs`, `tests/e2e/steps/health_check.rs`; feature file `health_check.feature` (the PHP file replaces the template's).

**Acceptance Criteria:**
- **Given** all dependencies up, **When** `GET /api/health` is called, **Then** it answers 204, and `health_check.feature` (1 scenario) passes.
- **Given** PostgreSQL or Valkey is down or slower than its timeout, or a key file is unreadable, **When** `GET /api/health` is called, **Then** it answers 500 with the PHP message, while `GET /healthz` (and `/ping`) still answer 200. A Kafka outage does not change the answer (`deviations.md`).
- **Given** the template's SQS probe, **When** the context is reworked, **Then** it is gone and `service healthcheck` probes readiness for the web role and the heartbeat for workers.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.7, 2.1, 2.2, 2.4

## Epic 3: Identity core

The user aggregate, credential cryptography, the users table with its cache, access tokens and the session store that every authentication flow uses.

### Story 3.1: User aggregate, value objects and domain events

As a developer, I want the user model with the PHP rules, so that every flow validates and records events the same way.

**Owns:** `crates/identity/user/domain/src/user/**`.

**Acceptance Criteria:**
- **Given** a password, **When** it is validated, **Then** the PHP policy applies (8 to 64 characters, at least one digit and one upper-case letter) with the PHP message keys in the PHP order.
- **Given** initials, **When** they are validated, **Then** whitespace-only values and values starting with a digit are rejected with the PHP keys.
- **Given** an e-mail change on the aggregate, **When** it is requested, **Then** `email` stays, `pending_email` is set and `EmailChangeRequested` is recorded; `has_password = None` reads as true.
- **Given** any mutation, **When** events are pulled, **Then** the recorded events match the PHP event list and are cleared.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.1, 1.4

### Story 3.2: Credential cryptography

As a security reviewer, I want the PHP hashing and encryption rules in Rust, so that tokens and secrets stay protected.

**Owns:** `crates/identity/user/domain/src/credential/**`, `crates/identity/user/infrastructure/src/crypto/**`.

**Acceptance Criteria:**
- **Given** a password, **When** it is hashed, **Then** bcrypt cost 12 is used on a blocking thread, PHP `$2y$` and `$2b$` hashes verify, and a hash of another cost reports that it needs a re-hash.
- **Given** a recovery code, **When** it is hashed, **Then** Argon2id with 19,456 KiB and one thread is used, matching is case-insensitive, and a bare SHA-256 value never matches.
- **Given** a 2FA secret, **When** it is encrypted, **Then** the output is base64 of IV(12) ‖ tag(16) ‖ ciphertext with a key-id prefix, and decryption with another key fails.
- **Given** a token candidate, **When** it is looked up, **Then** its SHA-256 hex is compared in constant time with the stored hash, and the stored hash itself never matches.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.1, 1.3, 1.4

### Story 3.3: Users table, repository and read cache

As a developer, I want the users table and a cached repository, so that reads are fast and duplicates are impossible.

**Owns:** migration `20270303000000_create_users`, `crates/identity/user/infrastructure/src/persistence/users.rs`, `crates/identity/user/infrastructure/src/cache/**`.

**Acceptance Criteria:**
- **Given** two concurrent registrations of one address in different case, **When** both insert, **Then** one succeeds and the other gets `DuplicateEmail`, mapped by the constraint name `uniq_users_normalized_email`; empty normalised e-mails are excluded from the index.
- **Given** a user, **When** it is read by id or e-mail, **Then** the cache keys `user.<id>` (600 s) and `user.email.<sha256>` (300 s) are filled, and an update or delete invalidates both, including the previous e-mail.
- **Given** Valkey is down, **When** a user is read, **Then** PostgreSQL answers and a warning is logged.
- **Given** a malformed id, **When** it is looked up, **Then** it parses to not found without a query error.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 3.1, 2.1, 2.4

### Story 3.4: Access tokens and the authenticated principal

As the gateway, I want RS256 access tokens with the PHP claims, so that I verify them and the service authenticates callers the same way.

**Owns:** `crates/identity/user/domain/src/access_token/**`, `crates/identity/user/infrastructure/src/jwt/**`, `crates/service/src/http/auth.rs`, `tests/e2e/steps/auth.rs`.

**Acceptance Criteria:**
- **Given** the mounted key pair, **When** a token is issued, **Then** it carries `sub`, `iss`, `aud`, `exp` (900 s), `iat`, `nbf`, `jti`, `sid` and `roles`, signed RS256.
- **Given** a token with a wrong issuer or audience, an expired one, or `roles` without `sid`, **When** it is presented, **Then** it is rejected with "Invalid access token claims." or the PHP 401 `about:blank` document.
- **Given** a token without `roles`, **When** it is verified, **Then** the principal has `ROLE_USER` only.
- **Given** both a bearer header and the `__Host-auth_token` cookie, **When** a request authenticates, **Then** the bearer wins; public paths skip authentication.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.5, 2.10, 2.11

### Story 3.5: Session, refresh-token and pending-2FA store

As a developer, I want the session tables with atomic guards, so that rotation, revocation and the 2FA hand-off are race-free.

**Owns:** `crates/identity/user/domain/src/session/**`, migration `20270305000000_create_sessions`, `crates/identity/user/infrastructure/src/persistence/{sessions,refresh_tokens,pending_two_factor}.rs`.

**Acceptance Criteria:**
- **Given** 8 parallel rotations of one refresh token, **When** they run, **Then** exactly one wins, and a second use inside the 60 s grace window is allowed once and supersedes the other tokens of the session.
- **Given** a superseded token, **When** it is presented, **Then** the session and all its refresh tokens are revoked.
- **Given** an expired session, refresh token or pending 2FA row that the reaper has not removed, **When** it is read, **Then** the expiry predicate rejects it.
- **Given** 8 parallel consumes of one pending 2FA row, **When** they run, **Then** exactly one wins.
- **Given** a user, **When** sessions are revoked by user with a reason, **Then** every active session and refresh token of the user is revoked and the reason is recorded.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 3.1, 2.1

## Epic 4: Sign-in, token refresh and sign-out

### Story 4.1: Sign-in with lockout

As a user, I want to sign in with e-mail and password, so that I get my tokens or the second-factor step, and an attacker gets locked out.

**Owns:** `crates/identity/user/{domain/src/lockout,application/src/command/sign_in,application/src/http/sign_in,application/src/graphql/sign_in}/**`, `crates/identity/user/infrastructure/src/lockout.rs`, `tests/e2e/steps/sign_in.rs`; feature files `signin.feature`, `account_lockout.feature`, `signin_story_1_1.feature`, `signin_story_1_2.feature`.

**Acceptance Criteria:**
- **Given** valid credentials, **When** `POST /api/signin` or `signInUser` is called, **Then** the PHP body (`2fa_enabled`, `access_token`, `refresh_token`) and, for REST, the `__Host-auth_token` cookie with the PHP attributes and Max-Age are returned; a 2FA user gets `pending_session_id` and no token or cookie.
- **Given** 20 failures within 3,600 s, **When** the next attempt arrives, **Then** the answer is 423 "Account temporarily locked" with `Retry-After: 900`, the lock is set once, and success or the end of the lock restarts counting.
- **Given** Valkey is down, **When** a sign-in arrives, **Then** it answers 503 with `Retry-After` and creates no session.
- **Given** an unknown e-mail, **When** a sign-in arrives, **Then** it answers 401 "Invalid credentials." after a dummy hash, and the audit channel records the failure.
- **Given** the four owned feature files (62 scenarios), **When** they are added to `enabled-features.txt` and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.7, 2.4, 2.9, 2.12, 3.2, 3.3, 3.4, 3.5

### Story 4.2: Token refresh

As a user, I want to refresh my tokens safely, so that a stolen refresh token is detected.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/refresh_token/**`, `tests/e2e/steps/token_refresh.rs`; feature file `token_refresh.feature`.

**Acceptance Criteria:**
- **Given** a valid refresh token, **When** `POST /api/token` or `refreshTokenUser` is called, **Then** a new access and refresh token pair is returned and the old one is rotated.
- **Given** a retry inside the grace window, **When** the old token is presented once more, **Then** it answers 200, and a later use of a superseded token answers 401 "Invalid refresh token." and revokes the session.
- **Given** concurrent refreshes, **When** they run, **Then** no error leaks storage details and at most one active token remains.
- **Given** `token_refresh.feature` (27 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 4.1

### Story 4.3: Sign-out and session lifecycle

As a user, I want to sign out of one or all sessions, so that my tokens and cookie stop working.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/{sign_out,sign_out_all}/**`, `tests/e2e/steps/session.rs`; feature files `session_lifecycle.feature`, `cookie_security.feature`.

**Acceptance Criteria:**
- **Given** an authenticated user, **When** `POST /api/signout` or `signOutUser` is called, **Then** the current session and its refresh tokens are revoked, the answer is 204 and the cookie is cleared.
- **Given** several sessions, **When** `POST /api/signout/all` or `signOutAllUser` is called, **Then** every session is revoked with the PHP reason.
- **Given** the cookie scenarios, **When** sign-in sets the cookie, **Then** it has the `__Host-` prefix, no Domain, Path `/`, Secure, HttpOnly, SameSite=Lax and Max-Age 900 or 2,592,000.
- **Given** `session_lifecycle.feature` and `cookie_security.feature` (45 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 4.1, 4.2

## Epic 5: OAuth 2 authorization server

### Story 5.1: OAuth domain, persistence and client seeding

As a developer, I want the OAuth model and tables, so that grants have a store.

**Owns:** `crates/identity/oauth/domain/**`, migration `20270501000000_create_oauth`, `crates/identity/oauth/infrastructure/src/persistence/**`, `crates/service/src/command/seed_oauth_client.rs`.

**Acceptance Criteria:**
- **Given** the four tables, **When** they are migrated, **Then** `oauth2_refresh_tokens.access_token` references access tokens with `ON DELETE SET NULL` and no other foreign key exists.
- **Given** a client is removed, **When** its tokens are read, **Then** they stay valid until expiry (no cascade).
- **Given** `seed-oauth-client` built with `test-fixtures`, **When** it runs outside a test, Schemathesis or load environment, **Then** it refuses.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 1.2, 2.1

### Story 5.2: Token endpoint and the client_credentials grant

As a service, I want a client-credentials token, so that I can call service-only operations.

**Owns:** `crates/identity/oauth/application/src/{token_endpoint,grant/client_credentials}/**`, `tests/e2e/steps/oauth.rs`.

**Acceptance Criteria:**
- **Given** a client authenticated by Basic auth or body credentials, **When** `POST /api/oauth/token` with `grant_type=client_credentials` is called, **Then** an access token with `ROLE_SERVICE` that `3.4` verifies is returned.
- **Given** `grant_type=password` with any body, **When** it is posted, **Then** the answer is 400 `unsupported_grant_type`, and no setting re-enables it.
- **Given** bad credentials or an unknown grant, **When** it is posted, **Then** the RFC 6749 error is returned with a static detail and the `oauth_token` limiter is keyed by client id.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.1, 3.4, 2.12

### Story 5.3: Authorization endpoint and authorization_code with PKCE

As a third-party client, I want the authorization-code flow with PKCE, so that a signed-in user can grant access.

**Owns:** `crates/identity/oauth/application/src/{authorize_endpoint,grant/authorization_code}/**`, `crates/service/src/oauth_resource_owner.rs`.

**Acceptance Criteria:**
- **Given** a signed-in user and a valid client, redirect URI and PKCE challenge, **When** `GET /api/oauth/authorize` is called, **Then** it redirects with a code valid for 10 minutes.
- **Given** the code and the verifier, **When** `grant_type=authorization_code` is posted, **Then** tokens are returned once and a second use fails.
- **Given** a wrong verifier, a plain challenge on a client that forbids it, or a mismatching redirect URI, **When** it is used, **Then** the PHP error is returned.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.2, 4.1

### Story 5.4: Refresh-token grant, revocation and expiry

As a third-party client, I want refresh tokens with reuse detection, so that the OAuth server matches the PHP behaviour.

**Owns:** `crates/identity/oauth/application/src/{grant/refresh_token,revocation}/**`; feature file `oauth.feature`.

**Acceptance Criteria:**
- **Given** a refresh token, **When** `grant_type=refresh_token` is posted, **Then** a new pair is returned and reusing the old one is rejected.
- **Given** a user or a client, **When** revocation by user or by client runs, **Then** every matching token is revoked.
- **Given** expired tokens, **When** clearing runs, **Then** they are removed and refresh tokens of a removed access token keep a null reference.
- **Given** `oauth.feature` (38 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.3

## Epic 6: Registration and account management

### Story 6.1: Registration

As a visitor, I want to create an account, so that I receive a confirmation mail.

**Owns:** `crates/identity/user/{domain/src/confirmation,application/src/command/create_user,application/src/http/create_user,application/src/graphql/create_user}/**`, migration `20270601000000_create_confirmation_tokens`, `crates/identity/user/infrastructure/src/persistence/confirmation_tokens.rs`, `tests/e2e/steps/users.rs`.

**Acceptance Criteria:**
- **Given** a valid body, **When** `POST /api/users` or `createUser` is called, **Then** 201 returns the PHP user document, a confirmation token (32 bytes, stored hashed, 24 h) and its mail intent are written in the same transaction, and `UserRegistered` is in the outbox.
- **Given** invalid input, **When** it is posted, **Then** the PHP 422 messages come in the PHP order, and a duplicate e-mail answers 409 `email.not.unique`.
- **Given** a registration, **When** it succeeds, **Then** `user_service_users_registered_total` grows.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 2.2, 2.6, 2.12, 3.2, 3.3, 3.4

### Story 6.2: E-mail confirmation and resend

As a new user, I want to confirm my address and ask for a new mail, so that my account becomes confirmed.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/{confirm_user,resend_confirmation}/**`.

**Acceptance Criteria:**
- **Given** a valid token, **When** `PATCH /api/users/confirm` or `confirmUser` is called, **Then** the user is confirmed, the token is consumed in the same transaction, and a stored hash or a reused token fails with 404.
- **Given** a token issued for an address that changed since, **When** it is used, **Then** it fails.
- **Given** resends, **When** `POST /api/users/{id}/resend-confirmation-email` or `resendEmailToUser` is called earlier than the backoff [1, 1, 3, 4, 1440, 0] minutes allows, **Then** it answers 429 "Cannot send new email till <ATOM>" with `retryAt`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 6.1

### Story 6.3: User reads

As a user, I want to read my account over REST and GraphQL, so that clients show my profile and never another user's.

**Owns:** `crates/identity/user/application/src/{query,http,graphql}/{get_user,list_users,me_user}/**`.

**Acceptance Criteria:**
- **Given** an authenticated user, **When** `GET /api/users` is called with `page` and `itemsPerPage` (≤ 100), **Then** a Hydra collection holding only the caller's own record is returned, and an unknown query parameter answers 400 `/errors/400`.
- **Given** another user's id, **When** `GET /api/users/{id}` or `user(id)` is called, **Then** the answer is 403; a missing user answers 404; `twoFactorEnabled` is visible to the owner only and `avatarUrl` is null when absent.
- **Given** `users(first, after)` and `meUser`, **When** they run, **Then** Relay connections with base64 offset cursors and the caller's record are returned.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 3.3, 3.4

### Story 6.4: Batch registration

As a service, I want to register many users in one call, so that imports are all-or-nothing.

**Owns:** `crates/identity/user/application/src/{command,http}/create_user_batch/**`, `crates/identity/user/infrastructure/src/persistence/users_batch.rs`.

**Acceptance Criteria:**
- **Given** a caller without `ROLE_SERVICE`, **When** `POST /api/users/batch` is called, **Then** it answers 401 or 403.
- **Given** an empty batch, more than `USER_BATCH_MAX_SIZE` entries, a missing or duplicate e-mail, **When** it is posted, **Then** the PHP 422 message is returned before any hashing or database work.
- **Given** a valid batch with a failure injected at the fifth insert, **When** it runs, **Then** no row is written; without the failure all rows and events are written in one transaction, and existing users are returned without events.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 6.1, 5.2

### Story 6.5: Account deletion

As a user, I want to delete my account, so that my data and sessions are gone.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/delete_user/**`, `crates/identity/user/application/src/deletion/**`.

**Acceptance Criteria:**
- **Given** the owner, **When** `DELETE /api/users/{id}` or `deleteUser` is called, **Then** 204 (REST) or the PHP payload (GraphQL) is returned, sessions and tokens are revoked, the user's rows are removed in one transaction and `UserDeleted` is in the outbox.
- **Given** another user or a missing user, **When** deletion is called, **Then** it answers 403 or 404.
- **Given** later stories register a `UserDeletionCleanup`, **When** a user is deleted, **Then** every registered cleanup runs in the same transaction, proven with a fake cleanup.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 6.3, 3.5

## Epic 7: Two-factor authentication

### Story 7.1: TOTP and recovery-code domain and stores

As a developer, I want the TOTP and recovery-code rules with atomic stores, so that codes cannot be replayed.

**Owns:** `crates/identity/user/domain/src/two_factor/**`, migration `20270701000000_create_recovery_codes`, `crates/identity/user/infrastructure/src/{persistence/recovery_codes,totp}.rs`.

**Acceptance Criteria:**
- **Given** a secret, **When** a code of the current or previous 30 s window is checked, **Then** it is accepted, older windows are rejected, and a time step at or below `last_accepted_totp_timestep` is rejected; 8 parallel checks of one code give one winner. **Given** a pending setup, **When** the confirming code is accepted, **Then** its time step is stored as `last_accepted_totp_timestep` in the same transaction (overwriting a stale value) and the same code is refused at sign-in while the next step's code is accepted.
- **Given** 8 recovery codes `XXXX-XXXX`, **When** one is used by 8 parallel requests, **Then** exactly one succeeds.
- **Given** the issuer `VilnaCRM`, **When** setup runs, **Then** the `otpauth://` URI matches the PHP format.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 3.1, 3.2, 3.3

### Story 7.2: Two-factor setup, confirmation, disabling and recovery codes

As a user, I want to manage two-factor authentication, so that my account needs a second factor.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/{setup_two_factor,confirm_two_factor,disable_two_factor,regenerate_recovery_codes}/**`, `tests/e2e/steps/two_factor.rs`; feature file `signin_story_2_2.feature`.

**Acceptance Criteria:**
- **Given** an authenticated user, **When** `POST /api/2fa/setup` or `setupTwoFactorUser` is called with an empty body, **Then** `otpauth_uri` and `secret` are returned and 2FA is not yet enabled; a non-empty REST body answers 400 "This operation does not accept request body content."
- **Given** a valid code, **When** `POST /api/2fa/confirm` is called, **Then** 2FA is enabled, 8 recovery codes are returned and the other sessions are revoked with reason `two_factor_enabled`.
- **Given** 2FA on, **When** `POST /api/2fa/disable` with a TOTP or recovery code is called, **Then** it answers 204, codes are deleted and the time step is cleared.
- **Given** a sign-in older than 300 s, **When** `POST /api/2fa/recovery-codes` is called, **Then** it answers 403 "Re-authentication required."
- **Given** `signin_story_2_2.feature` (3 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 7.1, 4.1

### Story 7.3: Second-factor sign-in completion

As a user with 2FA, I want to complete sign-in with a code, so that I get my tokens.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/complete_two_factor/**`; feature files `two_factor_auth.feature`, `signin_story_2_1.feature`.

**Acceptance Criteria:**
- **Given** a pending session and a valid TOTP or recovery code, **When** `POST /api/signin/2fa` or `completeTwoFactorUser` is called, **Then** tokens (and the REST cookie) are returned, with `recovery_codes_remaining` and `warning` when few codes remain.
- **Given** a wrong code, **When** it is sent, **Then** it answers 401 "Invalid two-factor code." and the pending session stays for a retry; after 5 failures the session is deleted and later attempts answer "Invalid or expired two-factor session."
- **Given** the `twofa_verification_user` limiter, **When** the pending session is known, **Then** it is keyed by its user.
- **Given** `two_factor_auth.feature` and `signin_story_2_1.feature` (59 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 7.2

## Epic 8: Profile changes

### Story 8.1: Profile update and password change

As a user, I want to update my profile and password, so that my account stays current and other sessions end when my password changes.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/{update_user,replace_user}/**`, `crates/identity/user/application/src/step_up.rs`; feature files `user_operations.feature`, `user_two_factor_enabled.feature`.

**Acceptance Criteria:**
- **Given** `PATCH /api/users/{id}` with merge-patch, **When** a field is null or blank, **Then** the PHP message "`<field>` must not be null/blank" is returned; an empty patch is a no-op.
- **Given** `PUT /api/users/{id}`, **When** a required field is missing, **Then** the PHP 422 is returned, and a new password equal to the old one does not count as a password change.
- **Given** a wrong current password, **When** the password is changed, **Then** it answers 400 "Old password is invalid"; a correct change revokes the other sessions with reason `password_change` and queues the notice mail.
- **Given** the step-up table, **When** a change needs it, **Then** a stale sign-in (over 300 s) or a missing 2FA code answers 403 and nothing changes.
- **Given** `user_operations.feature` and `user_two_factor_enabled.feature` (68 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.6, 6.2, 6.4, 6.5, 7.2

### Story 8.2: E-mail change request, confirmation and cancellation

As a user, I want to change my e-mail safely, so that the account moves only when I confirm from the new address.

**Owns:** `crates/identity/user/domain/src/email_change/**`, migration `20270802000000_create_email_change_requests`, `crates/identity/user/infrastructure/src/persistence/email_change_requests.rs`, `crates/identity/user/application/src/{command,graphql}/{confirm_email_change,cancel_email_change}/**`; feature file `user_graphql_operations.feature`.

**Acceptance Criteria:**
- **Given** a new address in an update, **When** it is applied, **Then** `pendingEmail` is set, one request per user exists (24 h, confirm and cancel tokens hashed), and mails go to the new and the old address.
- **Given** the confirm token, **When** `confirmEmailChangeUser` runs, **Then** the e-mail is replaced, the account is confirmed and every session and refresh token is revoked with reason `email_change`; the cancel token cannot confirm and the confirm token cannot cancel.
- **Given** an older request event, **When** it arrives after a newer one, **Then** it is skipped, and confirming a superseded request answers 409 `EmailChangeSuperseded`; expiry and duplicate-address branches cancel and commit before the error.
- **Given** 8 parallel confirmations, **When** they run, **Then** exactly one applies.
- **Given** `user_graphql_operations.feature` (34 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 8.1

### Story 8.3: First password for social-only accounts

As a user who signed up with a social provider, I want to set a password once, so that I can also sign in with it.

**Owns:** `crates/identity/user/application/src/{command,graphql}/set_password/**`; feature file `profile_changes_without_password.feature`.

**Acceptance Criteria:**
- **Given** a social-only account with a recent sign-in, **When** `setPasswordUser` runs, **Then** the password is set, `hasPassword` becomes true and sign-in with it works.
- **Given** an account with a password, **When** `setPasswordUser` runs, **Then** it answers 409; a second call answers 409.
- **Given** 2FA on, **When** no code or a wrong code is sent, **Then** it is refused; another user or no token is refused.
- **Given** `profile_changes_without_password.feature` (36 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 8.2

## Epic 9: Password reset

### Story 9.1: Password-reset request

As a user who forgot a password, I want to request a reset link, so that I can regain access without revealing whether an address exists.

**Owns:** `crates/identity/user/domain/src/password_reset/**`, migration `20270901000000_create_password_reset_tokens`, `crates/identity/user/infrastructure/src/persistence/password_reset_tokens.rs`, `crates/identity/user/application/src/{command,http,graphql}/request_password_reset/**`, `tests/e2e/steps/password_reset.rs`; feature files `password_reset.feature`, `graphql_password_reset.feature`.

**Acceptance Criteria:**
- **Given** any e-mail (known, unknown or duplicated), **When** `POST /api/reset-password` or `requestPasswordResetUser` is called, **Then** it answers 204 (or the PHP payload) after constant work, and only a known user gets a token (1 h, stored hashed) with its mail intent and event.
- **Given** a fourth request within an hour for one normalised e-mail, **When** it arrives, **Then** it answers 429 with the translated `error.password-reset-rate-limit-exceeded`; a blank, invalid or over-254-character e-mail answers 422.
- **Given** a request, **When** it succeeds, **Then** `user_service_password_reset_requests_total` grows.
- **Given** `password_reset.feature` and `graphql_password_reset.feature` (9 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 2.6, 2.12, 6.1

### Story 9.2: Password-reset confirmation

As a user with a reset link, I want to set a new password, so that old sessions and passkeys stop working.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/confirm_password_reset/**`, `crates/identity/user/application/src/credential_reset.rs`; feature file `password_reset_auth_integration.feature`.

**Acceptance Criteria:**
- **Given** a valid token and a compliant password, **When** `POST /api/reset-password/confirm` or `confirmPasswordResetUser` is called, **Then** it answers 204, the password changes, the lockout is cleared, every session is revoked with reason `password_reset`, and every registered credential-reset hook (passkeys) runs in the same transaction.
- **Given** an unknown, used or expired token, **When** it is used, **Then** it answers 404 or 400 with the PHP message, and a stored hash never works.
- **Given** `password_reset_auth_integration.feature` (12 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 9.1, 4.3

## Epic 10: Passkeys

### Story 10.1: WebAuthn adapter, passkey stores and production gate

As a developer, I want the WebAuthn verifier and passkey tables, so that the passkey flows have a safe base.

**Owns:** `crates/identity/user/domain/src/passkey/**`, migration `20271001000000_create_passkeys`, `crates/identity/user/infrastructure/src/{webauthn,persistence/passkey_challenges,persistence/passkey_credentials}.rs`, `crates/service/src/http/passkey_gate.rs`.

**Acceptance Criteria:**
- **Given** `PASSKEY_RP_ID`, `PASSKEY_RP_NAME` and `PASSKEY_ALLOWED_ORIGINS`, **When** options are created, **Then** they require a resident key and user verification, allow ES256 and RS256 and request attestation none.
- **Given** a challenge, **When** 8 parallel claims run or the challenge is at its expiry, **Then** exactly one claim wins before expiry and none at or after it.
- **Given** `APP_ENV=prod` and a readiness flag off, **When** a passkey REST path or GraphQL passkey mutation is called, **Then** it answers 503 `/errors/passkey-production-readiness`.
- **Given** the deletion and credential-reset registries, **When** a user is deleted or resets a password, **Then** the user's passkeys are removed.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 2.1, 2.10, 2.11, 3.3, 6.5, 9.2

### Story 10.2: Passkey sign-up

As a visitor, I want to sign up with a passkey, so that I need no password.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/passkey_sign_up/**`, `tests/e2e/steps/passkey.rs`; feature file `passkey_input_validation.feature`.

**Acceptance Criteria:**
- **Given** an unused e-mail, **When** sign-up options are requested, **Then** `challenge_id` and `public_key` are returned; a registered e-mail answers 409 "Email is already registered."
- **Given** a valid attestation, **When** sign-up completes, **Then** the account (without a password), the credential (default label "Passkey") and a session are created in one transaction, and a failure rolls all back.
- **Given** an unknown field in the options body, **When** it is posted, **Then** it is rejected as in PHP, and `passkey_input_validation.feature` (1 scenario) passes once enabled.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 10.1, 4.1

### Story 10.3: Passkey sign-in

As a user with a passkey, I want to sign in with it, so that I skip the password.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/passkey_sign_in/**`.

**Acceptance Criteria:**
- **Given** an unknown or known e-mail, **When** sign-in options are requested, **Then** the answer has the same shape, so existence is not revealed.
- **Given** a valid assertion, **When** sign-in completes, **Then** tokens and the cookie are returned, or the 2FA pending session when 2FA is on; an invalid assertion answers 401 "Invalid passkey credential." and counts no failure toward the lockout (as in PHP, `deviations.md` story 10.3); a locked account answers 423 before the assertion is looked at.
- **Given** Valkey is down, **When** passkey sign-in completes, **Then** it answers 503 with `Retry-After`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 10.2, 7.3

### Story 10.4: Passkey registration for signed-in users

As a signed-in user, I want to add a passkey, so that I can sign in with it later.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/passkey_registration/**`.

**Acceptance Criteria:**
- **Given** an authenticated user and an empty body, **When** registration options are requested, **Then** options are returned; without a token the answer is 401.
- **Given** a valid attestation, **When** registration completes, **Then** `credential_id` is returned, and a credential already registered answers 409 "Passkey credential is already registered."
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 10.2

## Epic 11: Social sign-in and identity linking

### Story 11.1: Social provider adapters and flow state

As a developer, I want provider clients and flow state, so that sign-in and linking share a safe base.

**Owns:** `crates/identity/user/domain/src/social/**`, migration `20271101000000_create_social_identities`, `crates/identity/user/infrastructure/src/{social,persistence/social_identities,persistence/social_identity_unlinks}.rs`, `tests/support/src/provider_server.rs`.

**Acceptance Criteria:**
- **Given** a provider of `github`, `google`, `facebook`, `twitter`, **When** a flow starts, **Then** a PKCE S256 pair and a state are created, the state is stored in Valkey as `oauth_state:<state>` for 600 s and bound to the `oauth_flow_binding` cookie; another provider answers 400 `unsupported_provider`.
- **Given** a provider that is slow or fails, **When** the callback exchanges the code, **Then** the provider timeouts apply and the error maps to the PHP code with a static detail.
- **Given** the tables, **When** a second identity for one provider account or a second link of one provider to one user is written, **Then** the unique constraints reject it, and the user-deletion cleanup removes the user's rows.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 2.4, 3.3, 6.5

### Story 11.2: Social sign-in

As a visitor, I want to sign in with a social account, so that I need no password.

**Owns:** `crates/identity/user/application/src/{command,http}/social_sign_in/**`, `tests/e2e/steps/social.rs`; feature file `oauth_social.feature`.

**Acceptance Criteria:**
- **Given** `GET /api/auth/social/{provider}`, **When** it is called, **Then** it answers 302 to the provider with the binding cookie.
- **Given** a callback with a verified e-mail, **When** no account exists, **Then** an account without a password is created and tokens are returned; a linked user with 2FA gets a pending session.
- **Given** an unverified provider e-mail (Facebook always), an unconfirmed local account or a replayed callback, **When** the callback runs, **Then** it answers with `UnverifiedProviderEmail`, `UnconfirmedAccountLink` or the replay error and never confirms or links the account.
- **Given** `oauth_social.feature` (4 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 11.1, 7.3

### Story 11.3: Social identity linking and unlinking

As a signed-in user, I want to link and unlink social accounts, so that I control my sign-in methods.

**Owns:** `crates/identity/user/application/src/{command,http,graphql,query}/{social_link,social_unlink,social_identities}/**`; feature file `social_identity_linking.feature`.

**Acceptance Criteria:**
- **Given** an authenticated user, **When** `POST /api/social-identities/{provider}/link` is called, **Then** the guards run in the PHP order (recent sign-in, cheap guards, then the 2FA step-up) and a refused request consumes no TOTP; success returns `authorization_url`, and an already linked provider answers 409 `PROVIDER_ALREADY_LINKED`.
- **Given** the link callback, **When** it completes, **Then** it issues no token and redirects to `FRONTEND_BASE_URL` + `OAUTH_SOCIAL_LINK_REDIRECT_PATH` with `social_link` and `provider`.
- **Given** `unlinkSocialIdentityUser`, **When** it would remove the last sign-in method, **Then** it answers 409 `LastSignInMethod`; otherwise a tombstone is written that blocks a silent re-attach, and 8 parallel unlinks give one winner.
- **Given** `socialIdentity` and `socialIdentities`, **When** they are queried, **Then** the provider account id never appears.
- **Given** `social_identity_linking.feature` (38 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 11.2, 8.3

## Epic 12: Avatars

### Story 12.1: Avatar image pipeline

As a user, I want my uploaded picture normalised, so that every avatar is a safe 512×512 WebP.

**Owns:** `crates/identity/user/domain/src/avatar/**`, `crates/identity/user/infrastructure/src/avatar/**`.

**Acceptance Criteria:**
- **Given** a file, **When** its type is sniffed, **Then** only JPEG, PNG and WebP pass, and the byte, 32-pixel minimum, `AVATAR_MAX_DIMENSION` and `AVATAR_MAX_PIXELS` limits are checked before decoding, with the eight PHP messages.
- **Given** an image with EXIF orientation 1 to 8, **When** it is processed, **Then** the orientation is applied, the largest centred square is cropped, the result is 512×512 WebP with alpha kept and no EXIF, and its size stays under the serving budget.
- **Given** a new avatar, **When** its key is generated, **Then** it matches `[a-f0-9]{32}\.webp`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 1.1, 1.3

### Story 12.2: Avatar upload, removal and serving

As a user, I want to upload, replace and remove my avatar, so that my profile shows it.

**Owns:** `crates/identity/user/application/src/{command,http,graphql}/{upload_avatar,remove_avatar,serve_avatar}/**`, `tests/e2e/steps/avatar.rs`; feature file `user_avatar.feature`.

**Acceptance Criteria:**
- **Given** the owner, **When** `POST /api/users/{id}/avatar` with the multipart field `avatar` is called, **Then** 200 returns the user with `avatarUrl` = `AVATAR_PUBLIC_BASE_URL/<key>`, and a replacement deletes the old object; a missing part or bad image answers 422 with the PHP message and an oversize body 413.
- **Given** the owner, **When** `DELETE /api/users/{id}/avatar` or `removeAvatarUser` is called, **Then** the object is deleted and `avatarUrl` becomes null; another user answers 403.
- **Given** the local driver, **When** `GET /api/avatars/{key}` is called, **Then** the WebP is served with `nosniff` and `public, max-age=86400, immutable`; with the S3 driver the answer is 404; a storage failure is 503.
- **Given** `user_avatar.feature` (18 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 12.1, 2.7, 6.3, 6.5

## Epic 13: Asynchronous processing, notifications, reaper, audit and resilience

### Story 13.1: Event subscribers on user.events.v1

As an operator, I want the asynchronous side effects to run once per event, so that retries and takeovers never duplicate them.

**Owns:** `crates/identity/user/application/src/subscriber/{avatar_cleanup,mail_records_cleanup,metrics}.rs`, `crates/service/src/consumers.rs`.

**Acceptance Criteria:**
- **Given** `UserDeleted` with an avatar key, **When** it is consumed twice, **Then** the object is deleted once and one `processed_messages` row exists.
- **Given** an e-mail-change confirmation that publishes three events under one `event_id`, **When** they are consumed, **Then** all three handlers run.
- **Given** a registration whose worker stalls after takeover, **When** both workers resume, **Then** one token and one mail exist.
- **Given** a subscriber failure, **When** it happens, **Then** `user_service_event_subscriber_failures_total` grows and the request that produced the event is unaffected.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.3, 8.2, 12.2

### Story 13.2: Account notifications

As notification-service, I want the unchanged account notification records, so that users are told about security-relevant changes.

**Owns:** `crates/identity/user/application/src/subscriber/account_notifications.rs`, `tests/e2e/steps/notifications.rs`; feature file `account_notifications.feature`.

**Acceptance Criteria:**
- **Given** password change, password reset, e-mail change, name change, 2FA on and off, sign-out of all sessions, social link and unlink, **When** they happen, **Then** one record with the PHP `user.account.*` code is written through the outbox to `notifications`, keyed by user id, without secrets.
- **Given** an update without change, or an e-mail change not yet confirmed, **When** it happens, **Then** no record is written.
- **Given** `ACCOUNT_NOTIFICATIONS_ENABLED=false`, **When** an event happens, **Then** no record is written.
- **Given** `account_notifications.feature` (4 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 13.1, 9.2, 11.3

### Story 13.3: Expired-row reaper

As an operator, I want expired rows removed on a schedule, so that tables stay small without affecting correctness.

**Owns:** `crates/service/src/command/reap.rs`, `crates/identity/{user,oauth}/infrastructure/src/persistence/reaper.rs`. (The reaper uses the expiry indexes that the table migrations already create; a no-op migration was dropped because `migrate-rollback` must change the schema.)

**Acceptance Criteria:**
- **Given** expired and live rows in every expiry table of FR-7, **When** `service reap` runs, **Then** expired rows are removed in bounded batches and live rows are kept.
- **Given** `--before`, **When** it is passed, **Then** only rows expired before that time are removed; published outbox rows older than 14 days and sent or failed mail rows past retention are removed.
- **Given** each expiry column, **When** the migration runs, **Then** it has an index, and `make migration-lint` and `make pooler-safety` pass.
- **Given** the story's change, **When** the DoD gates run with `make.sqlx_prepare` in the serialized step, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 7.1, 8.2, 9.1, 10.1, 11.1, 2.6

### Story 13.4: Authentication audit coverage

As a security reviewer, I want every authentication event on the audit channel without secrets, so that incidents can be traced.

**Owns:** `crates/identity/user/application/src/audit.rs`, `crates/service/tests/integration/audit_redaction.rs`.

**Acceptance Criteria:**
- **Given** sign-in success and failure, lockout, refresh and reuse, 2FA result, recovery-code use, password reset and session revocation, **When** each happens over REST and GraphQL, **Then** one `auth_audit` line with the PHP event name and only the allow-listed fields is written.
- **Given** the redaction test, **When** every flow runs with known secrets, **Then** no password, token, recovery code, secret or e-mail appears in any log line.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 4.3, 7.3, 9.2, 10.3, 11.2

### Story 13.5: Dependency loss and timeout behaviour

As an operator, I want defined behaviour when Valkey, Kafka, SMTP or the object store fail, so that outages are safe and bounded.

**Owns:** `crates/service/tests/integration/{valkey_loss,broker_outage,timeouts}.rs`, `docs/operations.md` timeout inventory.

**Acceptance Criteria:**
- **Given** Valkey stops, **When** password and passkey sign-in arrive, **Then** they answer 503 with `Retry-After` and no session; after a flush 19 failures do not lock and the 20th does.
- **Given** Kafka is down for the test's simulated outage, **When** registrations arrive, **Then** none fails and every event is published after recovery.
- **Given** each external dependency slower than its timeout, **When** a request needs it, **Then** it ends within its budget, and a config test asserts each timeout default.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 13.4

## Epic 14: Cross-cutting parity

Each story enables cross-cutting feature files that touch many endpoints and fixes the gaps they reveal in the owning modules.

### Story 14.1: Security headers and CORS parity

As an API client, I want the PHP headers and CORS on every endpoint, so that browsers behave the same.

**Owns:** `tests/e2e/steps/headers.rs`; feature files `security_headers.feature`, `cors.feature`; fixes in `crates/service/src/http/{headers,cors}.rs`.

**Acceptance Criteria:**
- **Given** every route, **When** it answers, **Then** the security headers and the `no-store` rule hold, and only the successful avatar serve keeps its cache header.
- **Given** an allowed and an unlisted origin, **When** they call REST and GraphQL, **Then** only the allowed origin gets CORS headers with credentials, and the default configuration allows none.
- **Given** `security_headers.feature` and `cors.feature` (52 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

### Story 14.2: Error format and GraphQL error-code parity

As an API client, I want identical error documents, so that error handling keeps working.

**Owns:** `tests/e2e/steps/errors.rs`; feature files `error_format.feature`, `graphql_error_codes.feature`; fixes in `crates/shared/application/src/{http,graphql}/`.

**Acceptance Criteria:**
- **Given** every error branch of the feature files, **When** it is triggered, **Then** the problem document has the PHP `type`, `title`, `detail` and `status`, and no response contains storage, framework or file-path details.
- **Given** GraphQL errors, **When** they are returned, **Then** `extensions.code` and `extensions.status` match the PHP table.
- **Given** `error_format.feature` and `graphql_error_codes.feature` (42 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

### Story 14.3: Rate-limit parity

As an operator, I want REST and GraphQL to share every limiter budget, so that no endpoint can be brute-forced through the other protocol.

**Owns:** `tests/e2e/steps/rate_limit.rs`, `crates/shared/application/src/rate_limit/coverage.rs`; feature file `rate_limiting.feature`.

**Acceptance Criteria:**
- **Given** the list of mutations whose REST twin has a limiter, **When** the coverage test enumerates them, **Then** each GraphQL arm consumes the same limiter and key, and the test fails when an arm is removed.
- **Given** limits enabled in the scenario, **When** each limiter's budget is exhausted, **Then** 429 with `Retry-After` is returned and the budget refills by the clock.
- **Given** `rate_limiting.feature` (49 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

### Story 14.4: Authorization gate and JWT validation parity

As a security reviewer, I want every route guarded exactly as in PHP, so that no operation is reachable without the right principal.

**Owns:** `tests/e2e/steps/auth_gate.rs`; feature files `auth_gate.feature`, `jwt_validation.feature`.

**Acceptance Criteria:**
- **Given** every route and mutation, **When** it is called anonymously, with another user's token, with a service token and with malformed, expired or mis-signed tokens, **Then** the PHP status and body are returned.
- **Given** item and collection reads, **When** another user calls them, **Then** 403 or only the caller's own record is returned.
- **Given** `auth_gate.feature` and `jwt_validation.feature` (89 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

### Story 14.5: Data protection and input validation parity

As a security reviewer, I want hostile input rejected and no sensitive field exposed, so that the API leaks nothing.

**Owns:** `tests/e2e/steps/input.rs`; feature files `data_protection.feature`, `input_validation.feature`.

**Acceptance Criteria:**
- **Given** empty, null, numeric, over-long, injection and XSS inputs, wrong content types and malformed JSON, **When** they are sent to sign-in, 2FA, refresh and 2FA management, **Then** the PHP status and message are returned and nothing is reflected.
- **Given** user responses over REST and GraphQL, **When** they are read, **Then** no password hash, token hash, secret or internal id appears.
- **Given** `data_protection.feature` and `input_validation.feature` (51 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

### Story 14.6: Localisation parity

As a Ukrainian-speaking user, I want every message in Ukrainian when I ask for it, so that the experience is unchanged.

**Owns:** `tests/e2e/steps/localization.rs`; feature files `user_localization.feature`, `user_graphql_localization.feature`.

**Acceptance Criteria:**
- **Given** `Accept-Language: uk`, **When** each REST and GraphQL error of the feature files is triggered, **Then** the Ukrainian text of the catalogue is returned with `Content-Language: uk`.
- **Given** no or an unsupported language, **When** the same errors are triggered, **Then** English is returned.
- **Given** `user_localization.feature` and `user_graphql_localization.feature` (46 scenarios), **When** they are enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

### Story 14.7: GraphQL authentication parity

As a GraphQL client, I want the authentication mutations to behave as in PHP, so that GraphQL sign-in flows keep working.

**Owns:** `tests/e2e/steps/graphql_auth.rs`; feature file `graphql_authentication.feature`.

**Acceptance Criteria:**
- **Given** the GraphQL sign-in, 2FA, refresh and sign-out mutations, **When** they run, **Then** the payloads match PHP and GraphQL sign-in sets no cookie.
- **Given** `graphql_authentication.feature` (25 scenarios), **When** it is enabled and `make.e2e_tests` runs, **Then** all pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 5.4, 8.3, 10.4, 11.3, 12.2, 13.2

## Epic 15: Kubernetes deploy assets

### Story 15.1: Production image hardening

As the platform, I want a hardened image for every role, so that pods run with least privilege.

**Owns:** `Dockerfile` runtime stage, `make/service.mk` target `image-runtime-test`, `scripts/service/image-runtime-test.sh`.

**Acceptance Criteria:**
- **Given** the production image, **When** `make image-runtime-test` runs, **Then** it proves uid 10001, a read-only root (`touch /x` fails), no shell, package manager, git, `.env*` or `*.pem`, no setuid or file-capability binary, and ports 8080 and 9090.
- **Given** the web role and a worker role, **When** they start against compose, **Then** each reports healthy, and stopping a dependency or the consumer loop makes it unhealthy.
- **Given** the image, **When** `make image-scan` runs, **Then** Trivy finds no high or critical issue.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.3, 2.13

### Story 15.2: Helm chart for the web service

As the platform, I want a chart with values per environment, so that Argo CD can deploy the service.

**Owns:** `deploy/helm/user-service/{Chart.yaml,values*.yaml,values.schema.json,templates/web*,templates/service*,templates/hpa*,templates/pdb*,templates/configmap*,tests/web_test.yaml}`, `make/service.mk` target `helm-test`.

**Acceptance Criteria:**
- **Given** `values-local.yaml`, `values-test.yaml` and `values-prod.yaml`, **When** each is rendered, **Then** the render succeeds, and a missing required key (for example `frontendBaseUrl`) fails it.
- **Given** the web workload, **When** it is rendered, **Then** it has startup and liveness on `/healthz`, readiness on `/api/health`, a `preStop` sleep, a grace period longer than the drain, `maxUnavailable: 0`, spread over nodes and small requests.
- **Given** the chart, **When** `make helm-test` runs helm-unittest, **Then** a test fails on any `StatefulSet`, PVC or CNPG `Cluster`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass.

**Depends on:** 15.1

### Story 15.3: Workers, migrate Job and reaper CronJob

As the platform, I want the workers, the schema migration and the reaper in the chart, so that background work runs safely.

**Owns:** `deploy/helm/user-service/templates/{worker-outbox,worker-events,migrate-job,reap-cronjob}*`, `deploy/helm/user-service/tests/{workers,jobs}_test.yaml`.

**Acceptance Criteria:**
- **Given** `worker-outbox` and `worker-events`, **When** they are rendered, **Then** each runs its subcommands with fixed replicas, a heartbeat liveness check and a grace period longer than the drain.
- **Given** the `migrate` PreSync Job, **When** it is rendered, **Then** its DSN host is the `-rw` service, and a test fails when it is the pooler.
- **Given** the `reap` CronJob, **When** it is rendered, **Then** it runs every 5 minutes with `concurrencyPolicy: Forbid`.
- **Given** the story's change, **When** `make helm-test` runs, **Then** it passes.

**Depends on:** 15.2

### Story 15.4: Network policy, pod security and sealed secrets

As a security reviewer, I want default-deny networking and sealed secrets, so that a compromised pod reaches only what it needs.

**Owns:** `deploy/helm/user-service/templates/{networkpolicy,secrets}*`, `deploy/helm/user-service/tests/security_test.yaml`, `docs/secrets.md` rotation register.

**Acceptance Criteria:**
- **Given** the rendered policies, **When** the tests inspect egress, **Then** web reaches the pooler, Valkey, Kafka, R2 443, provider hosts 443 and the flag relay; workers reach SMTP 587, Kafka and the pooler; the migrate Job reaches only `-rw`; RFC 1918 and link-local ranges are denied.
- **Given** every pod, **When** it is rendered, **Then** it meets Pod Security `restricted` (non-root, read-only root, no capabilities, seccomp RuntimeDefault).
- **Given** the secrets, **When** they are rendered, **Then** they reference sealed secrets per environment and no plaintext value is in the repository.
- **Given** the story's change, **When** `make helm-test` and `make secrets-scan` run, **Then** they pass.

**Depends on:** 15.3

### Story 15.5: Observability pack

As an on-call engineer, I want dashboards, alerts with runbooks and an SLO, so that I see and act on problems.

**Owns:** `deploy/observability/**`, `deploy/helm/user-service/templates/{servicemonitor,prometheusrule}*`, `docs/runbooks/`.

**Acceptance Criteria:**
- **Given** the dashboard JSON, **When** it is loaded, **Then** it shows request rate, errors, p95, sign-in outcomes, lockouts, outbox and consumer lag, mail backlog, pool saturation and worker restarts.
- **Given** the `PrometheusRule`, **When** promtool tests run, **Then** every alert fires on its fixture, has a runbook link that exists in `docs/runbooks/`, and the 99.5 % SLO burn-rate rules for sign-in and registration are present.
- **Given** the story's change, **When** `make helm-test` and the promtool tests run, **Then** they pass.

**Depends on:** 15.2, 2.9

### Story 15.6: Flags and exposure ladder

As a release manager, I want the exposure flag files with a lint, so that rollout steps are safe.

**Owns:** `deploy/flags/{test,prod}.yaml`, `make/service.mk` target `flags-lint`, `scripts/service/flags-lint.sh`.

**Acceptance Criteria:**
- **Given** `user-service.k8s-exposure`, **When** the files are read, **Then** the default is off and the steps are QA cohort, 1, 5, 25, 50 and 100 %.
- **Given** a file with no default-off, a removed flag still referenced in code, or a step above 5 % without a signed availability record, **When** `make flags-lint` runs, **Then** it fails.
- **Given** the story's change, **When** `make flags-lint` runs, **Then** it passes.

**Depends on:** 2.8

### Story 15.7: Argo Rollouts canary and post-deploy gate

As a release manager, I want a canary with automatic verification, so that a bad release rolls back.

**Owns:** `deploy/helm/user-service/templates/{rollout,analysis,gate-jobs}*`, `tests/deployed-smoke/`, `make/service.mk` target `check-gate-lanes`.

**Acceptance Criteria:**
- **Given** a TEST deploy, **When** the PostSync Jobs run, **Then** the deployed smoke suite, Schemathesis and the k6 smoke run with deadlines, create and delete their own accounts and leave nothing behind; a red, late or undeclared Job fails the verification.
- **Given** prod, **When** the canary advances, **Then** a read-only GET smoke is an analysis step that aborts and rolls back on failure.
- **Given** the lane list, **When** a lane is removed, **Then** `make check-gate-lanes` fails.
- **Given** the story's change, **When** `make helm-test` runs, **Then** it passes.

**Depends on:** 15.3

### Story 15.8: Tilt fragment and gateway route file

As a developer, I want the service in the local cluster loop and its routes for the gateway, so that the platform wires it without hand edits.

**Owns:** `deploy/Tiltfile`, `deploy/routes/user-service.json`, `crates/service/src/command/routes_export.rs`, `make/service.mk` target `routes-drift`.

**Acceptance Criteria:**
- **Given** the OpenAPI snapshot, **When** the route file is generated, **Then** it lists every public operation and excludes `/metrics` and `/healthz`, and `make routes-drift` fails when the file is stale.
- **Given** the Tilt fragment, **When** it is loaded, **Then** it builds the image and deploys the chart with `values-local.yaml`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 15.2

### Story 15.9: Metrics needed by the observability pack

As an on-call engineer, I want the service to expose the metrics that the alerts, the dashboard and the canary analysis query, so that none of them reads a series that does not exist.

**Owns:** `crates/shared/domain/src/metrics.rs`, `crates/shared/domain/src/port/sampling.rs`, `crates/shared/application/src/metrics/`, `crates/shared/infrastructure/src/telemetry/prometheus.rs`, `crates/shared/infrastructure/src/persistence/backlog.rs`, `crates/service/src/command/worker.rs` (the management listener of the workers), `docs/metrics.md`.

**Acceptance Criteria:**
- **Given** an API request, **When** it completes, **Then** `user_service_http_request_duration_seconds` records its duration with the labels `endpoint` (route template), `operation` (method) and `status` (class), and `user_service_endpoint_operations_total` carries the same three labels.
- **Given** a sign-in failure that reaches the limit, **When** the account is locked, **Then** `user_service_account_lockouts_total` grows once; a rate limiter that refuses a request grows `user_service_rate_limit_rejections_total{limiter}`, and a bucket store that does not answer grows `user_service_rate_limit_store_failures_total`.
- **Given** a running web pod or worker, **When** `/metrics` is scraped, **Then** the database pool gauges (`max`, `open`, `idle`, `in_use`) are there, and a web pod also sets the outbox and mail backlog gauges from a sampler that runs every 15 seconds with plain queries that are safe behind `PgBouncer`.
- **Given** the consumer, **When** it handles or parks a message, **Then** `user_service_consumer_messages_consumed_total{topic}` or `user_service_consumer_messages_failed_total{topic}` grows and the last-poll and last-processed timestamps move; the relay counts `user_service_outbox_publish_failures_total{reason="broker"}`.
- **Given** `outbox-relay`, `consume` and `mail-relay`, **When** they run, **Then** each serves `/metrics` on `APP_MANAGEMENT_PORT`.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 2.9, 13.1, 15.5

## Epic 16: Delivery, contracts and close-out

### Story 16.1: Contract snapshots and diffs against main

As an API client, I want proof that the contract did not change, so that no client breaks.

**Owns:** `.github/openapi-spec/spec.yaml`, `.github/graphql-spec/spec`, `crates/service/src/openapi/tests.rs`, `crates/service/src/graphql/schema/tests.rs`.

**Acceptance Criteria:**
- **Given** the regenerated snapshots, **When** `make openapi-diff base_ref=origin/main` and `make graphql-diff base_ref=origin/main` run, **Then** they report no breaking change, and from this story on both are blocking.
- **Given** the 35 operations, **When** the OpenAPI pinning test runs, **Then** each documented operation exists with the PHP `operationId` and component names.
- **Given** the snapshots, **When** `make validate-contract-snapshots` and `make validate-openapi-spec` run, **Then** both pass.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 14.1, 14.2, 14.3, 14.4, 14.5, 14.6, 14.7

### Story 16.2: Schemathesis against the production image

As a maintainer, I want the API fuzzed against its contract, so that undocumented behaviour is caught.

**Owns:** `crates/service/src/command/seed_schemathesis.rs`, `docker-compose.schemathesis.yml`, `scripts/service/schemathesis-seed.sh`.

**Acceptance Criteria:**
- **Given** the production image with seeded data, **When** `make schemathesis-validate` runs, **Then** every check passes.
- **Given** the seeding command, **When** the binary is built without `test-fixtures` or runs outside `APP_ENV=schemathesis`, **Then** the command is absent or refuses to run.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 16.1, 15.1

### Story 16.3: k6 load, soak and memory scenarios

As a maintainer, I want the PHP load scenarios on the Rust service, so that performance budgets hold.

**Owns:** `tests/Load/**` except the protected files and pointers.

**Acceptance Criteria:**
- **Given** the PHP REST and GraphQL scripts, **When** they are ported, **Then** each operation has a scenario with smoke, average, stress and spike profiles and p95 and error budgets, and the protected health thresholds are unchanged.
- **Given** CI, **When** `make smoke-load-tests` runs, **Then** every budget holds.
- **Given** the soak profile, **When** it runs the long-running flows, **Then** memory stays bounded, and a compose restart under load loses no request.
- **Given** the story's change, **When** `make lint-load-tests` runs, **Then** it passes.

**Depends on:** 16.1

### Story 16.4: CI workflows and supply-chain gates

As a maintainer, I want CI that enforces every gate without AWS, so that the PR and later changes stay safe.

**Owns:** `.github/workflows/**`, `.github/dependabot.yml`, `docs/repository-settings.md`, `make/service.mk` targets `service-checks` and `no-legacy`.

**Acceptance Criteria:**
- **Given** the template workflows, **When** they are adapted, **Then** no AWS, load-test-on-EC2 or LocalStack job remains, and a service workflow runs `make service-checks` (pooler safety, migration lint, no-EMF, no-legacy, flags lint, chart tests, promtool, route drift).
- **Given** PRs, **When** they run, **Then** gitleaks, cargo-deny, cargo-audit, dependency review and Trivy block on findings, scheduled jobs run them daily or weekly on `main`, and every action and image is pinned by SHA or digest.
- **Given** PR workflows, **When** the static secret-isolation check runs, **Then** no PR job has a write token, secret or `persist-credentials: true`.
- **Given** the release workflow, **When** it runs on `main`, **Then** it builds a signed multi-arch image with SBOM and provenance and no cloud credentials.
- **Given** the story's change, **When** `make lint-repo` runs, **Then** it passes.

**Depends on:** 16.2, 15.8

### Story 16.5: Full acceptance run of every scenario (813 PHP scenarios; 879 at the head)

As the issue owner, I want all PHP scenarios run together, so that parity is proven in one run.

**Owns:** `tests/e2e/enabled-features.txt` (removed), `tests/e2e/main.rs` runner change.

**Acceptance Criteria:**
- **Given** the allow-list, **When** it is removed, **Then** the harness runs every file under `features/`.
- **Given** the 36 PHP files and the rewritten template files, **When** `make.e2e_tests` runs three times in a row, **Then** all 813 PHP scenarios pass every time with 0 failed and 0 skipped steps. At the head the harness runs 879 scenarios and 5,069 steps in 42 files (the PHP files plus the added ones); three runs are recorded in `evidence/gate-runs.md`.
- **Given** the diff of `features/` against `main`, **When** it is compared with the PRD change register, **Then** they match.
- **Given** the story's change, **When** the DoD gates run, **Then** they pass at 100 % coverage.

**Depends on:** 16.1

### Story 16.6: Remove the PHP code base

As a maintainer, I want no PHP left, so that the repository is a pure Rust service.

**Owns:** deletion of `legacy/`, the `legacy/` entries of the lint ignore files (protected, labelled), `make/service.mk` `no-legacy` exception list (emptied), and the protected leftovers of the AWS stack under the same label: the `aws-*` entries of `architecture.toml`, `AWS_CLI_IMAGE` of `make/tool-versions.mk`, the `aws-load-tests` permissions of `.claude/settings.json` and the LocalStack and `aws-load-tests` cases of `tests/CLI/bats/`.

**Acceptance Criteria:**
- **Given** the parity run is green, **When** `legacy/php/` is deleted, **Then** no `*.php`, `composer.*`, PHP tool config or Symfony file remains.
- **Given** the ignore files, **When** the `legacy/` entries are removed under the `approved-config-change` label, **Then** `make validate-configuration` passes and every bar is equal or tighter.
- **Given** the repository, **When** `make no-legacy` runs, **Then** it finds no `mongodb`, `aws-*`, LocalStack, SQS, SES API, EMF, ECR or PHP reference and has no exception list.
- **Given** the story's change, **When** `make lint-repo` runs, **Then** it passes.

**Depends on:** 16.5, 16.4

### Story 16.7: Repository documentation, skills and architecture model

As a maintainer or agent, I want the guidance to describe the Rust service, so that future work follows the right rules.

**Owns:** `AGENTS.md`, `README.md`, `CLAUDE.md` (outside the governance block), `.claude/skills/**`, `.claude/rust-sdlc.yml` (via `/rs-sdlc-setup`), `docs/**`, `workspace.dsl`, `CHANGELOG.md`.

**Acceptance Criteria:**
- **Given** the docs, **When** `make docs-check` runs, **Then** it passes and the Verification section of `AGENTS.md` equals `make ci-list`.
- **Given** `workspace.dsl`, **When** `make validate-architecture-model` runs, **Then** every crate is a component and PostgreSQL, PgBouncer, Valkey, Kafka, SMTP, R2 and GO Feature Flag are modelled.
- **Given** the PHP skills, **When** they are replaced by the Rust skill set, **Then** no skill names Symfony, Doctrine, MongoDB, PHPInsights, Deptrac, Psalm or AWS EMF.
- **Given** `/rs-sdlc-setup`, **When** it runs, **Then** `.claude/rust-sdlc.yml` validates and the governance block is present in `CLAUDE.md`.

**Depends on:** 16.6

### Story 16.8: Verification evidence pack

As a reviewer, I want one place that proves every requirement, so that the FR/NFR gate and QA can pass.

**Owns:** `specs/621-rust-rewrite/` evidence additions only (the review gate's files), PR description.

**Acceptance Criteria:**
- **Given** the PRD, **When** the FR/NFR review gate runs, **Then** every FR and NFR has test or gate evidence and the gate records ready for each.
- **Given** the PHP test classes under `main`, **When** the story test maps are merged, **Then** every unit and integration class maps to a Rust test, and every UR-SEC row names a test that fails when its fix is removed (proven by a mutation run on the guards of FR-6, the expiry predicate and the owner-only rule).
- **Given** the disposition table, **When** it is checked, **Then** every open issue and PR has a row, and the list to close after merge is in the PR description.
- **Given** the final head, **When** `make ci` runs, **Then** every stage passes and every required check is green on the PR.

**Depends on:** 16.7, 16.3
