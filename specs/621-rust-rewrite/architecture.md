# Architecture: user-service in Rust (#621)

## Tech Stack

- Rust toolchain 1.100.1, edition 2024
- Crates (runtime): axum 0.8.9, tokio 1.54, tower 0.5, tower-http 0.7, async-graphql 7.2.1, utoipa 6.0, utoipa-axum 0.3, utoipa-swagger-ui 10.0, serde, serde_json, sqlx 0.9 (postgres, runtime-tokio, tls-rustls-aws-lc-rs, macros, migrate, uuid, time), time, uuid (v4, v5, v7), ulid, redis 1.8.3 (tokio-rustls-comp, script, sentinel, connection-manager), krafka =0.32.1 (rustls-aws-lc-rs), lettre 0.11 (no default features; builder, smtp-transport, pool, hostname, tokio1, tokio1-rustls, aws-lc-rs), object_store 0.14 (aws feature, S3-compatible endpoint), webauthn-rs 0.6.3, totp-rs 6.0, bcrypt 0.19, argon2 0.6, aes-gcm, sha2, hmac, subtle, base64, rand 0.10, jsonwebtoken 10.4.0 (aws_lc_rs, use_pem), oauth2 5.0, reqwest (rustls on aws-lc-rs, json), image 0.25 (jpeg, png, webp), kamadak-exif 0.6, minijinja 3.1, open-feature 0.3, open-feature-ofrep 0.1.3, validator 0.21, clap 4.6, dotenvy, thiserror 2, async-trait, futures-util, tracing 0.1.44, tracing-subscriber 0.3.23 (json, env-filter)
- Crates (tests): cucumber 0.23, rstest, proptest 1.12, fake 5.1, http-body-util, tower (util)

## Constraints

(a) Commit convention: commit each story with the hooks active as `<type>(#621): story N.M <title>` (type one of feat, fix, refactor, build, chore, ci, docs, style, perf, test). Stay on the branch the plugin checked out (`claude/optimistic-lamport-kogqc1`) and never commit on `main`; never push, the plugin command pushes; never bypass a hook.

(b) Story dispatch: a story whose `Depends on:` stories are done is independent.
When the rust-backend-sdlc:rust-implementer agent is available, independent stories may run as parallel subagents under the DB rule; otherwise implement stories sequentially under the same DB rule.
DB rule: parallel agents run only the DB-free targets `make.format` (make format), `make.lint_code` (make lint-code), `make.unit_tests` (make unit-tests), `make.architecture` (make architecture) and `make.complexity` (make complexity); one serialized verify step at a time runs the DB-backed targets `make.setup_test_db` (make setup-test-db), `make.integration_tests` (make integration-tests), `make.tests_with_coverage` (make tests-with-coverage), `make.e2e_tests` (make e2e-tests) and `make.sqlx_prepare` (make sqlx-prepare). A target that reads not available is skipped and reported.

- A story edits only the paths its Owns line names, plus one registration line per slot file; Cargo.toml dependency lines and Cargo.lock are merged by regenerating the lock, never by hand.
- Protected files (protected-config.toml) change only in stories 1.3 and 16.6, under the approved-config-change label.
- Migration versions are 2027 + two-digit epic + two-digit story + 000000 (story 3.3 is 20270303000000; a second one adds 100).
- PHP behaviour is read from legacy/php/ until story 16.6 deletes it; port behaviour and texts, not PHP structure.
- The e2e harness runs every file under features/; feature text changes only with a row in the PRD change register.
- openapi-diff and graphql-diff against main are reported, not blocking, until story 16.1; a story that changes a route regenerates both snapshots, never edits them by hand.
- No #[allow], #[mutants::skip], coverage exclusion or lowered bar is added; fix the code.
- No aws-*, SQS, SES API, EMF, MongoDB or LocalStack reference in new code, config or docs. The `aws-config` and `aws-sdk-sqs` entries of the protected `architecture.toml` (`forbidden_transitive` of the application and domain layers, and the infrastructure allow-list) are removed in story 16.6, together with the other protected leftovers.

## 1. Workspace layout

```text
crates/
  identity/user/{domain,application,infrastructure}     users, credentials, sessions, 2FA, passkeys, social, avatars, reset, e-mail change
  identity/oauth/{domain,application,infrastructure}    OAuth 2 server: clients, access tokens, codes, refresh tokens
  internal/health-check/{domain,application,infrastructure}
  shared/{domain,application,infrastructure}            kernel, outbox, consumers, Valkey, mail, i18n, storage, flags, telemetry, HTTP and GraphQL platform
  service/                                              composition root and the single binary
tests/support  tests/e2e  xtask  migrations  features  deploy  tests/Load  legacy/php (until 16.6)
```

`[contexts]` of `architecture.toml` keeps the template's entry `health-check = ["shared"]` and gets no entry for `user` or `oauth`: the protected architecture check accepts only `shared` as a dependency target, and a context may always use itself and `shared`. OAuth reaches users through a `ResourceOwner` port declared in `oauth-application` and implemented in `crates/service` over `user-application`.

Binary subcommands of `service`: `serve`, `migrate [--revert]`, `outbox-relay`, `mail-relay`, `consume`, `reap [--before]`, `redrive --topic --limit [--dry-run] [--from-oldest]`, `replay-outbox --from --to`, `register-oauth-client --name [--scopes]`, `healthcheck`, `openapi-export`, `graphql-export`, `routes-export`, `check-config`; with the `test-fixtures` feature only: `seed-oauth-client`, `seed-schemathesis`.

## 2. Component placement

Each module below is a file plus a sibling `tests.rs` (`foo.rs` + `foo/tests.rs`). "Slot" means the file story 1.5 creates empty and the owning story fills.

### shared

| Layer | Module | Content | Story |
| --- | --- | --- | --- |
| domain | `clock`, `id`, `email`, `event`, `error` | `Clock` and `IdGenerator` ports, `NormalizedEmail`, `DomainEvent` with `event_id`/`event_type`, error taxonomy | 1.4 |
| application | `outbox` | `OutboxWriter` port used inside a unit of work, envelope builders for `user.events.v1` (UUID v7) and `notifications` (UUID v5) | 2.2 |
| application | `consumer` | `EventHandler` port, handler registry, retry policy | 2.3 |
| application | `kv` | `KeyValueStore` port (atomic increment with window, set-NX with TTL, get/set JSON with TTL, get-and-delete, delete), `FailMode` | 2.4 |
| application | `i18n` | `Translator` port, locale negotiation | 2.5 |
| application | `mail` | `MailIntent`, `CurrencyCheck` port, template keys | 2.6 |
| application | `storage` | `ObjectStore` port | 2.7 |
| application | `flags` | `FlagEvaluator` port, flag key constants | 2.8 |
| application | `audit`, `metrics` | audit event types and allow-list, metric catalogue | 2.9 |
| application | `http` | problem document, domain-error mapping, JSON/JSON-LD negotiation, Hydra helpers, client-address resolver, UUID path rule, query-parameter rules | 2.10 |
| application | `graphql` | context, error extension (`code`, `status`), IRI ids, Relay connection helpers, `Iterable` scalar, `Node` | 2.11 |
| application | `rate_limit` | limiter catalogue (29), REST matcher, GraphQL mutation extractor, `RateLimiter` port | 2.12 |
| infrastructure | `persistence` | pool (statement cache on behind PgBouncer 1.21 or later, `max_prepared_statements` at least its capacity), `MIGRATOR`, unit of work, outbox repository and relay batch, `processed_messages` | 2.1, 2.2, 2.3 |
| infrastructure | `kafka` | krafka producer (idempotent, `acks=all`) and consumer, retry and DLQ topics, redrive | 2.2, 2.3 |
| infrastructure | `valkey` | `redis` adapter with TLS, ACL, Sentinel, Lua scripts | 2.4 |
| infrastructure | `i18n` | JSON catalogues (en, uk; messages and validators) and the ICU-subset formatter | 2.5 |
| infrastructure | `mail` | lettre SMTP transport, `mail_deliveries` repository, lease and fencing, AES-256-GCM payload, minijinja templates | 2.6 |
| infrastructure | `storage` | object_store S3 adapter for R2, local filesystem driver | 2.7 |
| infrastructure | `flags` | OpenFeature client with the OFREP provider | 2.8 |
| infrastructure | `telemetry` | Prometheus registry and `MetricsLayer`, JSON formatter with `trace_id`, PII scrubber, `auth_audit` writer | 2.9 |
| infrastructure | `rate_limit` | token bucket in Valkey (Lua, clock passed in) | 2.12 |

### identity/user

| Layer | Module | Content | Story |
| --- | --- | --- | --- |
| domain | `user` | `User` aggregate, `UserId`, `Initials`, `Password` policy, `PendingEmail`, `AvatarKey`, events `UserRegistered`, `UserConfirmed`, `UserUpdated`, `EmailChangeRequested`, `EmailChanged`, `PasswordChanged`, `UserDeleted`, `UserRepository` port | 3.1 |
| domain | `credential` | `PasswordHasher`, `SecretCipher`, `TokenGenerator`, `TokenHash` ports | 3.2 |
| domain | `session` | `Session`, `RefreshToken`, `PendingTwoFactor`, `SessionStore` port, revocation reasons | 3.5 |
| domain | `access_token` | claims, roles, `AccessTokenIssuer`/`Verifier` ports | 3.4 |
| domain | `lockout` | lockout policy (20/3,600/900), `LockoutStore` port | 4.1 |
| domain | `two_factor` | TOTP policy, recovery codes, `TwoFactorStore` port | 7.1 |
| domain | `confirmation` | confirmation token, resend backoff | 6.1, 6.2 |
| domain | `email_change` | `EmailChangeRequest` with sequence | 8.2 |
| domain | `password_reset` | reset token | 9.1 |
| domain | `passkey` | challenge, credential, ports | 10.1 |
| domain | `social` | `SocialIdentity` and the unlink tombstone, flow state, profile, provider and the provider list, events, error; the ports `SocialIdentityRepository`, `SocialUnlinkRepository`, `SocialProviderClient`, `SocialEventSink`, `FlowStateStore` and `SocialFlows` | 11.1 |
| domain | `avatar` | image rules and messages, `AvatarProcessor` port | 12.1 |
| application | `command/*`, `query/*`, `http/*`, `graphql/*` | one module per operation, named after the PHP operation (`sign_in`, `refresh_token`, `create_user`, ...) | owning story |
| application | `deletion` | `UserDeletionCleanup` registry run in the delete transaction | 6.5 |
| application | `subscriber/*` | handlers of `user.events.v1` | 13.1, 13.2 |
| infrastructure | `persistence/*` | sqlx repositories, one file per table | owning story |
| infrastructure | `crypto` | bcrypt, Argon2id, AES-256-GCM, SHA-256, random tokens | 3.2 |
| infrastructure | `jwt` | jsonwebtoken RS256 issuer and verifier | 3.4 |
| infrastructure | `webauthn` | webauthn-rs adapter | 10.1 |
| infrastructure | `social` | oauth2 and reqwest provider clients | 11.1 |
| infrastructure | `avatar` | image and kamadak-exif pipeline | 12.1 |

### identity/oauth

| Layer | Module | Content | Story |
| --- | --- | --- | --- |
| domain | `client`, `grant`, `scope`, `token`, `code` | client registry, grants, scopes (`email`, `profile`), TTLs (access PT1H, refresh P1M, code PT10M) | 5.1 |
| application | `token_endpoint`, `authorize_endpoint`, `grant/*` | grant handlers, RFC 6749 errors | 5.2 to 5.4 |
| infrastructure | `persistence/*` | four OAuth tables | 5.1 |

### internal/health-check and service

- health-check: `Dependency` probes for PostgreSQL, Valkey and key material (the outbox relay checks Kafka at start, `deviations.md`); the SQS probe is removed (2.13).
- service: `config/*` (one file per variable group, story 1.5 creates them all), `bootstrap` (adapters, router assembly from the per-area slots), `http/slots.rs` and `graphql/slots.rs` (one `routes()` and one merged object per feature area, filled by the owning story), `command/*` (subcommands).

## 3. Relational schema

Database `users`, login `users`, schema `public`; `timestamptz`, snake_case. Tables (owner story): `users` (3.3), `auth_sessions`, `auth_refresh_tokens`, `pending_two_factor` (3.5), `confirmation_tokens` (6.1), `recovery_codes` (7.1), `email_change_requests` (8.2), `password_reset_tokens` (9.1), `passkey_challenges`, `passkey_credentials` (10.1), `social_identities`, `social_identity_unlinks` (11.1), `oauth2_clients`, `oauth2_access_tokens`, `oauth2_authorization_codes`, `oauth2_refresh_tokens` (5.1), `outbox_messages` (2.2), `processed_messages` (2.3), `mail_deliveries` (2.6). Column types, indexes and unique constraints follow section 3 of `specs/573-k8s-migration-e14-e33/architecture.md`, minus the Doctrine and export columns; `confirmation_tokens` holds `token_hash char(64)` primary key, `user_id` unique, `email`, `times_sent`, `allowed_to_send_after`, `expires_at`.

## 4. Ephemeral state in Valkey

| Key family | Use | Fail mode |
| --- | --- | --- |
| `signin_lockout_<sha256>`, `signin_lock_<sha256>` | lockout counter and lock | closed (503 with `Retry-After`) |
| `rl:<limiter>:<key>` | token buckets | closed (503) |
| `oauth_state:<state>` | social flow state, 600 s | closed |
| `user.<id>`, `user.email.<sha256>`, tag sets | read cache (600 s, 300 s) | open (read from PostgreSQL, warn) |

## 5. Messaging

Outbox rows are written in the aggregate's transaction; `outbox-relay` claims them under a lease (`claim_token`, `claimed_until`; two short statements, no transaction or pooled connection held while it publishes, one row of a key at a time so that the order of a key holds; owner decision of 2026-12-20, `docs/adr/0013-leased-claim-outbox-relay.md`) and publishes them to `user.events.v1` (all domain events) and `notifications` (account notifications, written by the subscriber of 13.2 through the outbox). `consume` reads `user.events.v1` with handlers registered per story, records `processed_messages (event_id, event_type)` in the handler transaction, retries through `user.events.v1.retry` and parks in `user.events.v1.dlq` (retention ≥ 14 days). `mail-relay` sends `mail_deliveries` rows under a lease.

## 6. Request pipeline

Order, as in PHP: body-size limit (413), configuration fail-closed guards, GraphQL batch rejection (400), method check (405 with `Allow`), rate limiting (endpoint limiters, deferred GraphQL limiter, global limiter), passkey production gate, invalid UUID (404), query-parameter rules (400), authentication (bearer over cookie), the handler; on the way out: problem rendering with translation, security headers and the `no-store` rule, `Content-Language`, CORS.

## 7. Test strategy

- Unit: sibling `tests.rs` per module with the fakes of `tests/support` (one per port, `new()` and `failing()`), rstest and proptest with fixed seeds.
- Integration: `tests/integration/*.rs` per infrastructure crate against compose PostgreSQL (also through PgBouncer), Valkey, Kafka, Mailpit, MinIO and the GO Feature Flag relay; one test per atomic guard with 8 parallel writers.
- End-to-end: the cucumber harness runs the PHP feature files in process against a scenario database, with the fake clock and in-memory fakes for the Valkey-backed ports, bus, mailer, object store, providers and flags.
- Contract: snapshot regeneration, oasdiff and GraphQL diff against `main`, Spectral, Schemathesis against the production image.
- Load: k6 ports of the PHP scripts; smoke in CI.
- Each story records a test map from the PHPUnit classes of its area to the Rust tests (FR-51).

## 8. Deploy

`deploy/helm/user-service/` modelled on notification-service's chart (templates kept as `*.yaml.txt`, `values.yaml`, `values-{local,test,prod}.yaml`, `values.schema.json`, `tests/*_test.yaml`): web Rollout (Argo Rollouts canary), `worker-outbox` and `worker-events` Deployments, PreSync `migrate` Job, `reap` CronJob (every 5 minutes, `concurrencyPolicy: Forbid`), PostSync gate Jobs, Service, HPA for web, PDB, NetworkPolicy, ServiceMonitor, PrometheusRule, sealed-secret references; `deploy/flags/`, `deploy/routes/user-service.json`, `deploy/Tiltfile`, `deploy/observability/`, `deploy/kafka/topics.yaml` (topic list applied by a chart Job; the platform runs Kafka without Strimzi).
