# PRD: user-service rewritten in Rust for the Kubernetes platform (#621)

## Executive Summary

user-service moves from PHP (Symfony 7.2, API Platform 4.1, MongoDB ODM, AWS SQS/SES/S3/EMF) to a Rust workspace derived from `rust-service-template`, in place in this repository and in one pull request. The Rust service keeps the public contract exactly (35 REST operations, the GraphQL schema, cookies, headers, problem documents, localisation), proves parity with the 813 scenarios of the 36 existing feature files (the suite holds 918 scenarios in 43 files on 2026-12-23), and runs on the new platform: PostgreSQL 19 on CloudNativePG behind PgBouncer in transaction mode, Valkey, Kafka through a transactional outbox, SMTP, an S3-compatible object store (Cloudflare R2) and GO Feature Flag. The pull request ends with the PHP code base removed, the template gates green (100 % line and function coverage, clippy, architecture, cargo-deny, contracts, Schemathesis, smoke load tests, image scan), deploy assets in `deploy/`, and a recorded disposition for every open issue. There is no data migration: the old environments hold no data.

Requirement ids: `FR-<n>` and `NFR-<n>` are this PRD's; `UR-FR-*`, `UR-NFR-*` and `UR-SEC-*` are the consolidated requirements of the issue mapping, traced in the tables after `## Product Scope`. Every requirement names the gate or the observable behaviour that proves it.

## Functional Requirements

### Contract and parity

- **FR-1 REST parity.** Every operation of `.github/openapi-spec/spec.yaml` on `main` (35 operations) answers with the same path, method, status codes, body shape (JSON, JSON-LD with Hydra fields, `application/problem+json`), cookies and headers. Proof: `make.openapi_diff` against `main` reports no breaking change; `make.schemathesis_validate` passes; the owning feature files pass. (Issue AC 1)
- **FR-2 GraphQL parity.** The schema exported by `service graphql-export` is semantically identical to `.github/graphql-spec/spec` on `main`, including `node`, the `Iterable` scalar, the `emptyResponse`, `healthCheck` and `authPayload` artefacts, `<verb>User` mutation names, IRI ids (`/api/users/{uuid}`), Relay connections with base64 offset cursors and `clientMutationId` echo. Proof: `make.graphql_diff` against `main` reports no change. (Issue AC 1)
- **FR-3 Acceptance suite parity.** The 813 scenarios of the 36 PHP files under `features/`, and the scenarios of the files added since (43 files, 918 scenarios and 5,388 steps on 2026-12-23), pass in `make.e2e_tests` with Rust step definitions in the PHP step wording, 0 failed and 0 skipped steps; the feature text changes only where the change register below lists a reason. (Issue AC 2, UR-FR-31)

### Accounts and identity

- **FR-4 Registration and batch.** `POST /api/users` and `createUser` register with the PHP validation order and messages and 409 on a duplicate. `POST /api/users/batch` is `ROLE_SERVICE` only, rejects more than `USER_BATCH_MAX_SIZE` (100) before any hashing or database work, validates in sequence (empty, too large, e-mail rules), returns existing users without events, and is all-or-nothing in one transaction (a test injects a failure mid-batch). Password hashing runs off the async executor. (UR-FR-02, UR-SEC-17)
- **FR-5 Unique normalised e-mail.** A partial unique index `uniq_users_normalized_email (normalized_email) WHERE normalized_email <> ''`; a violation maps to the duplicate error by constraint name; two racing registrations of one address in different case give one 201 and one 409. (UR-FR-03)
- **FR-53 Account management.** E-mail confirmation (`PATCH /api/users/confirm`, `confirmUser`), confirmation resend with the backoff minutes [1, 1, 3, 4, 1440, 0] and 429 with `retryAt`, reads (`GET /api/users` returning only the caller's own record, `GET /api/users/{id}` owner-only with 403, `user`, `users`, `meUser`), deletion (`DELETE /api/users/{id}`, `deleteUser`) that revokes sessions and removes the user's rows and avatar object. Proof: `user_operations.feature`, `user_graphql_operations.feature`.
- **FR-43 Profile and e-mail change.** `PUT`/`PATCH /api/users/{id}` and `updateUser` keep the PHP null and blank messages, the PUT required fields, `changesPassword` false when the new password equals the old, `InvalidPassword` 400, and the step-up table (sign-in within 300 s, the 2FA code when enabled). An e-mail change sets `pendingEmail`, mails both addresses, and is applied only by the confirmation token, which confirms the account and revokes every session; cancel leaves the account unchanged; a stale request (older sequence) never replaces a newer one and answers 409 `EmailChangeSuperseded`; one pending request per user. `setPasswordUser` sets a first password for social-only accounts once (409 afterwards). (UR-SEC-19, UR-SEC-20)
- **FR-40 Object-level authorization.** REST and GraphQL item reads and writes are owner-only (403 for another user); collections return only the caller's own record. (UR-SEC-12)

### Authentication

- **FR-46 Sign-in, refresh and sign-out.** `POST /api/signin`/`signInUser`, `POST /api/token`/`refreshTokenUser`, `POST /api/signout[/all]`/`signOutUser`/`signOutAllUser` with the PHP bodies, the `__Host-auth_token` cookie (Secure, HttpOnly, SameSite=Lax, Path=/, Max-Age 900 or 2,592,000 with remember-me), the 2FA branch returning `pending_session_id`, constant-work timing for unknown e-mails and bcrypt re-hash when the cost differs.
- **FR-32 Access tokens.** RS256 JWTs with `sub`, `iss = JWT_ISSUER`, `aud ∋ JWT_AUDIENCE`, `exp` (900 s), `iat`, `nbf`, `jti`, `sid`, `roles`; issuer and audience always validated ("Invalid access token claims."); a token without `roles` gets `ROLE_USER`, never `ROLE_SERVICE`; a token with `roles` must carry `sid`; the bearer header wins over the cookie. (UR-SEC-01)
- **FR-38 Refresh rotation.** Refresh tokens are stored as SHA-256 hashes; rotation is one conditional write; a legitimate retry inside the 60 s grace window answers 200 once; after any grace reuse a session holds at most one active refresh token; presenting a superseded token revokes the session and all its tokens ("Invalid refresh token."). (UR-SEC-09)
- **FR-39 Lockout.** 20 failures within 3,600 s lock the account for 900 s (423 with `Retry-After: 900`); the increment is one atomic server-side operation; the lock is set once (NX) and never refreshed; the counter is deleted at the lock; keys are SHA-256 of the normalised e-mail; success and password reset clear the counter. (UR-SEC-10)
- **FR-34 Two-factor authentication.** Setup, confirm (8 recovery codes, other sessions revoked), disable, regenerate (sign-in within 300 s) and sign-in completion; TOTP SHA1/6/30 s accepting the current and previous window; `last_accepted_totp_timestep` rejects a replay and advances atomically and is cleared on disable; confirming the setup sets it to the step of the confirming code (overwriting the old value, in the transaction that turns 2FA on), so that code cannot sign in again (a deliberate deviation from PHP, RFC 6238 section 5.2); at most 5 failed attempts per pending session, then the session is deleted; recovery codes hashed with Argon2id (≥ 19,456 KiB), matched case-insensitively, consumed by one atomic guard; a bare SHA-256 value never matches. REST and GraphQL behave alike. (UR-SEC-03, UR-SEC-13)
- **FR-44 Passkeys.** Sign-up, sign-in and registration options and completion over REST and GraphQL with WebAuthn (ES256, RS256; attestation none; resident key and user verification required); 32-byte challenges claimed once by a strict `expires_at > now` guard; sign-in options never reveal whether an e-mail exists; the production gate answers 503 `/errors/passkey-production-readiness` unless both readiness flags are on.
- **FR-45 Password reset.** `POST /api/reset-password` and `requestPasswordResetUser` always answer 204 (unknown or duplicate e-mails included), do constant work, create no token or event for an unknown user, and are limited 3/h per normalised e-mail (429 with the translated message) and 5/h per IP; confirmation deletes the user's passkeys, clears the lockout and revokes all sessions. (UR-SEC-04)
- **FR-33 Hashed single-use tokens.** Reset, confirmation and e-mail-change tokens are stored only as SHA-256 hashes, looked up by hashing the candidate and compared in constant time; submitting a stored hash fails; a confirmation token is bound to its e-mail and invalid after an e-mail change; raw tokens exist only in the encrypted mail payload; the 2FA secret is AES-256-GCM encrypted with a key-id prefix. (UR-SEC-02, UR-SEC-21)
- **FR-31 OAuth 2 authorization server.** `GET /api/oauth/authorize` and `POST /api/oauth/token` serve `client_credentials`, `authorization_code` with PKCE and `refresh_token` with RFC 6749 errors; `grant_type=password` answers 400 `unsupported_grant_type` whatever the body and no setting re-enables it; refresh reuse is rejected; expired tokens are cleared with `refresh → access` set to null; revocation by user and by client; removing a client leaves its tokens until expiry. (UR-FR-32, UR-SEC-08)
- **FR-37 Social sign-in and linking.** Google, GitHub, Facebook and Twitter with PKCE S256, state in Valkey for 600 s and the `oauth_flow_binding` cookie; a provider e-mail is trusted only when verified (Facebook never), never auto-links to an unconfirmed account and never force-confirms it; linking is an authenticated step-up flow that consumes no TOTP when refused; the link callback issues no tokens and redirects to `FRONTEND_BASE_URL` + `OAUTH_SOCIAL_LINK_REDIRECT_PATH`; unlinking the last sign-in method is refused; a tombstone prevents a silent re-attach; `socialIdentities` never exposes the provider account id. (UR-SEC-07)

### Platform behaviour

- **FR-6 Atomic guards.** Every single-use or rotate-once rule is one conditional statement whose affected-row count is the result: refresh rotation and grace, recovery-code use, pending-2FA consume, passkey challenge claim, passkey credential record, e-mail-change consume, refresh supersede, social-unlink tombstone. Proof: an integration test per guard with 8 parallel writers and exactly one winner. (UR-FR-04)
- **FR-7 Expiry without cleanup, and the reaper.** Every read rejects an expired row by predicate even before the reaper runs; `service reap` removes expired rows in bounded batches from every expiry table (sessions, refresh tokens, reset tokens, pending 2FA, used recovery codes, e-mail-change requests, passkey challenges, OAuth tokens and codes, confirmation tokens, sent or failed mail rows, published outbox rows older than `OUTBOX_PUBLISHED_RETENTION_DAYS` = 14) with an index on each expiry column. (UR-FR-05, UR-FR-06, UR-FR-30)
- **FR-8 Pooler safety.** No `SET`, `RESET`, advisory lock, `LISTEN`/`NOTIFY`, `PREPARE`/`DEALLOCATE`, `DECLARE CURSOR`, temporary table or `search_path` change in code or migrations (a static check fails on any); the sqlx statement cache is on only behind PgBouncer 1.21 or later with `max_prepared_statements` at least `DATABASE_STATEMENT_CACHE_CAPACITY` (default 100; `0` is accepted only for a direct URL, because unnamed statements fail behind the pooler), see the deviations of story 2.1; `statement_timeout` is set on the role; the integration suite passes through a compose PgBouncer in transaction mode. (UR-FR-07)
- **FR-9 Migrations.** sqlx migrations are expand-only (a lint rejects drop, rename, narrowing type change and NOT NULL without default); `service migrate` runs against `DATABASE_MIGRATION_URL` (the `-rw` service, never the pooler); schema N and code N-1 both run. (UR-FR-08)
- **FR-10 Schema conventions.** snake_case, `timestamptz`, `users.id uuid`, other ids `varchar`, an indexed `user_id` on every per-user table, no foreign keys between user tables, within OAuth only `refresh → access ON DELETE SET NULL`; malformed ids parse into typed newtypes and map to not found as pinned. (UR-FR-09, UR-NFR-17)
- **FR-11 Outbox and `user.events.v1`.** Domain events are written to `outbox_messages` in the aggregate's transaction and relayed at least once (idempotent producer, `acks=all`) with the envelope `id` (UUID v7), `type`, `occurredAt`, `data`, key = user id; ids and event name only, never a raw token or e-mail; a contract test pins the envelope. (UR-FR-10, UR-SEC-21)
- **FR-12 Account notifications.** The `notifications` record keeps the PHP `BusEnvelope` (`id` = UUID v5 of event id and type, `type`, `occurredAt`, `userId`, `data`), ≤ 64 KiB, key = user id, the unchanged `user.account.*` codes, written through the outbox and switched off by `ACCOUNT_NOTIFICATIONS_ENABLED`. (UR-FR-11)
- **FR-13 Idempotent consumers.** Delivery identity is `(event_id, event_type)`; a `processed_messages` row is written in the handler transaction; every message delivered twice gives one side effect; all three events of an e-mail-change confirmation are processed; a stalled worker resuming after takeover yields one token and one mail. (UR-FR-12, #574)
- **FR-14 Mail delivery.** All mail goes through SMTP; a durable `mail_deliveries` intent is written in the token transaction (unique on event, type, subscriber and role), sent after a currency check under a lease with a fencing token and a deterministic `Message-ID`, with the failure reasons `permanent_rejection`, `message_rejected`, `max_attempts`, `lease_expired` and `rcpt_breaker_exhausted`; the payload is AES-256-GCM encrypted with a key-id prefix; templates and texts match PHP, including the "Welcome1" typo. (UR-FR-13)
- **FR-15 Retry, dead letters, redrive and replay.** Bounded retries through `<topic>.retry` with backoff and `<topic>.dlq` with `x-error-class`, scrubbed `x-error-message` and `x-attempts`; `service redrive --topic --limit --dry-run` republishes with the same `event_id` and `event_type`; `service replay-outbox --from --to` republishes published rows; a broker outage fails no registration and loses no event. (UR-FR-14)
- **FR-16 Health.** `GET /healthz` is liveness with no downstream call; `GET /api/health` is readiness (PostgreSQL `SELECT 1`, Valkey, each with a bounded timeout, and key material readable; Kafka is checked by the outbox relay at start, not here, see `deviations.md`) answering 204 or 500 with the PHP body; a missing key fails readiness and leaves liveness up. (UR-FR-15)
- **FR-17 Keys and secrets.** JWT, OAuth, 2FA, mail-payload keys and the application secret come only from mounted files or the environment; the service never generates keys, refuses to start in prod on an empty, committed or development default, and has no plaintext-2FA fallback. (UR-FR-16, UR-SEC-16)
- **FR-18 Metrics.** Prometheus text on the management listener (9090), outside the gateway routes, with the catalogue `user_service_endpoint_invocations_total`, `user_service_endpoint_operations_total`, `user_service_users_registered_total`, `user_service_users_updated_total`, `user_service_password_reset_requests_total`, `user_service_event_subscriber_failures_total`, `user_service_outbox_publish_failures_total`, `user_service_outbox_pending`, `user_service_outbox_oldest_age_seconds`, `user_service_mail_delivery_backlog`, `user_service_mail_deliveries_failed_unacknowledged`; bounded labels without user id, e-mail or token; a grep gate fails on EMF or CloudWatch strings. (UR-FR-17)
- **FR-19 Logs.** JSON on stdout, a `trace_id` from `traceparent` on every line, the keys `email`, `password`, `token`, `code`, `secret`, `authorization` scrubbed and no e-mail in any message string. (UR-FR-18, UR-SEC-16)
- **FR-20 Authentication audit.** A separate `auth_audit` channel with one line per event (`auth.signin.success`/`failure`, `auth.lockout`, `auth.token.refresh` and reuse, 2FA result, recovery-code use, password reset, session revocation) and only the allow-listed fields; a redaction test proves no password, token, recovery code, secret or e-mail appears. (UR-FR-19)
- **FR-21 Valkey loss.** Sign-in and passkey sign-in fail closed with 503 and `Retry-After`, no session and no skipped lockout check; after a flush counters restart without error; every Valkey-backed feature is classed fail-open (cache) or fail-closed (security counters, limiters, social state). (UR-FR-20)
- **FR-22 Feature flags.** OpenFeature over OFREP to the GO Feature Flag relay; flag keys are constants, defaults are off, evaluation has a 200 ms timeout and a per-request memo and never fails a request. (UR-FR-21)
- **FR-23 Frontend URL and CORS.** `FRONTEND_BASE_URL` is required (an `https://` origin without a path; `http` allowed only in dev and test) and builds every link; CORS allows only the configured origin regex, deny-all by default, credentials only for an allowed origin, methods GET POST PUT PATCH DELETE, headers Content-Type Authorization X-Request-Id X-Correlation-Id, expose `Link`, max age 3,600. (UR-FR-22, UR-SEC-11)
- **FR-24 Avatars.** Multipart field `avatar`, type sniffed by content (JPEG, PNG, WebP), byte, dimension and pixel limits checked before decode with the PHP messages (422), body cap 413, EXIF orientation applied and stripped, centre crop, 512×512 WebP, key `[a-f0-9]{32}.webp`, `nosniff` and `public, max-age=86400, immutable` on a served avatar, owner-only, a replacement deletes the old object, a deleted user's object is removed; R2 through an S3-compatible client without AWS crates. (UR-FR-23)
- **FR-25 In-app rate limiting parity.** The 29 PHP limiters with their env names, defaults, keys and order (endpoint limiters before the global one, consumed even when a later limiter rejects), 429 problem with `Retry-After` only; every GraphQL mutation with a REST limiter consumes the same limiter and key, aliases and multiple root fields included, and a test fails when a GraphQL arm is missing; limiter state in Valkey, fail-closed. Moving limiters to the gateway is deferred. (UR-FR-24 in part, UR-SEC-04)
- **FR-26 Workers.** `worker-outbox` and `worker-events` run as their own Deployments with fixed replicas, a termination grace longer than the drain and a liveness check on a heartbeat file touched by the loop. (UR-FR-25)
- **FR-27 Deploy artefacts.** A Helm chart with values for local, test and prod and a `values.schema.json` that fails a render on a missing key, sealed-secret references, `deploy/routes/user-service.json` generated from the OpenAPI snapshot without `/metrics` and `/healthz`, a Tilt fragment, helm-unittest tests including one that fails on a `StatefulSet`, PVC or CNPG `Cluster`. (UR-FR-26)
- **FR-28 Post-deploy gate.** Argo Rollouts canary for the web workload; after a TEST deploy, Jobs run the deployed smoke suite, Schemathesis and the k6 smoke with deadlines, creating and deleting their own accounts; in prod a read-only GET smoke is a canary analysis step that aborts and rolls back. (UR-FR-27)
- **FR-29 Operability.** A Grafana dashboard and `PrometheusRule` alerts, each with a runbook link, tested with promtool; an availability SLO for `POST /api/signin` and `POST /api/users` with multi-window burn rate. (UR-FR-28)
- **FR-30 Flags and exposure.** `deploy/flags/{test,prod}.yaml` define `user-service.k8s-exposure` (default off, QA cohort, then 1, 5, 25, 50, 100 %); a flags lint fails on a missing default-off, on removal while referenced and on a step above 5 % without a signed availability record. (UR-FR-29)
- **FR-35 Client address.** The client IP comes only from the configured gateway header when the peer is a trusted gateway address, else the peer address; client-supplied forwarding headers are ignored and the fallback is counted. (UR-SEC-05)
- **FR-36 No test hook in prod.** Seeding and cleanup commands for Schemathesis and load tests are compiled only with the `test-fixtures` feature and refuse to run outside their environment. (UR-SEC-06)
- **FR-41 Static error detail.** OAuth and other error responses carry a static, provider-agnostic `detail`; upstream text, `client_id`, secrets and host names go to the error log only. (UR-SEC-14)
- **FR-42 GraphQL hardening.** Batch requests answer 400; depth ≤ 20 and complexity ≤ 500; introspection off in prod; no "Did you mean" suggestion in any error. (UR-SEC-15)
- **FR-47 Localisation.** en (default) and uk chosen by `Accept-Language`, `Content-Language` on the response, translated validation, domain and GraphQL messages and e-mails, texts identical to the PHP catalogues.

### Delivery

- **FR-48 PHP removal and documentation.** No PHP file, Composer file or PHP tool configuration remains; `AGENTS.md`, `README.md`, `CLAUDE.md`, `.claude/skills/`, `docs/` and `workspace.dsl` describe the Rust service on PostgreSQL, Valkey, Kafka, SMTP and R2. (Issue scope, UR-NFR-12)
- **FR-49 Open issue dispositions.** Every open issue and pull request has a row in the disposition table below: met by a story, superseded with a reason, or deferred with a reason. (Issue AC 4)
- **FR-50 Security fixes preserved.** Every UR-SEC requirement (the fixes of the `specs/security-*` bundles and the closed security issues) has a named Rust test that fails when the fix is removed. (Issue AC 5)
- **FR-51 Ported unit and integration behaviour.** Every PHPUnit unit and integration test class under `legacy/php/tests/{Unit,Integration}` maps to a Rust unit, integration or e2e test, recorded in a test map per story and checked in story 16.8. (Issue AC 3)
- **FR-52 Review gate, QA and CI.** The BMAD FR/NFR review gate passes for every FR and NFR, a black-box QA pass finds no open defect, and every required CI check is green on the pull request. (Issue AC 6)

## Non-Functional Requirements

- **NFR-1 Coverage.** 100 % line and function coverage on the whole workspace through `make.tests_with_coverage`; no exclusion beyond the template's process entry points.
- **NFR-2 Mutation.** Zero surviving or timed-out mutants on the diff (`make mutation-tests-diff`), with the mutation shard size tuned for the larger code base. Owner decision of 2026-12-20: mutation testing is on demand (`make mutation-tests`, `make mutation-tests-diff`) plus the scheduled run; it is no longer a pull-request or `make ci` gate.
- **NFR-3 Static gates.** `make.lint_code`, `make.complexity` (cognitive complexity 8, 50 lines, 5 arguments), `make.architecture`, cargo-deny, unused dependencies and crate isolation report zero findings; no `#[allow]`, `#[mutants::skip]` or coverage exclusion is added.
- **NFR-4 Image.** Multi-stage, distroless, uid 10001, read-only root, no capabilities, ports 8080 and 9090, no shell, compiler, package manager, git, `.env*` or `*.pem`; Trivy finds no high or critical issue; an image-runtime test asserts it for the web and worker roles, healthy and unhealthy. (UR-NFR-01)
- **NFR-5 Timeouts.** Every external call has an env-driven timeout (PostgreSQL connect and statement, Valkey connect and command, Kafka produce and consume, SMTP, object store, social providers, flag relay 200 ms, request budget); config tests assert each default; a slow broker never blocks a request past its budget. (UR-NFR-02)
- **NFR-6 Zero-downtime release.** Canary with `maxUnavailable: 0`, expand-only schema, N and N-1 compatible, SIGTERM drain longer than `preStop` plus endpoint removal; a compose test proves a restart under load loses no request. (UR-NFR-03)
- **NFR-7 Hardening.** Pod Security `restricted`, default-deny NetworkPolicy with egress only to the pooler, the `-rw` service (migrate Job), Valkey, Kafka, SMTP 587 (workers), R2 443, provider hosts 443 (web) and the flag relay; RFC 1918 and link-local probes denied; proven by chart tests. (UR-NFR-04)
- **NFR-8 No legacy stack.** A gate fails on any `mongodb`, `aws-*`, LocalStack, SQS, SES API, EMF, ECR or PHP reference in dependencies, source, configuration, compose, CI and docs, with no exception list after story 16.6. (UR-NFR-05)
- **NFR-9 Protected configuration.** Quality bars are tighten-only; protected files change only in the labelled stories 1.3 and 16.6; `make validate-configuration` is a required check. (UR-NFR-06, #451)
- **NFR-10 Supply chain.** gitleaks on PRs and weekly; cargo-deny and cargo-audit on PRs and daily on `main`; dependency review; Trivy on the image; every action and image pinned by SHA or digest. (UR-NFR-07, UR-SEC-18)
- **NFR-11 Contract gates.** OpenAPI and GraphQL breaking-change diffs against the base fail the PR; snapshot drift fails and never auto-commits; Schemathesis in CI; PR workflows read-only with `persist-credentials: false`. (UR-NFR-08)
- **NFR-12 Performance budgets.** k6 smoke, average, stress and spike scenarios for the REST and GraphQL operations with p95 and error budgets; the smoke profile is a CI gate. (UR-NFR-08b)
- **NFR-13 Release.** The release workflow builds a multi-arch, digest-referenced, cosign-signed image with SBOM and provenance and no cloud credentials; titles follow `type(#issue): subject`. (UR-NFR-09)
- **NFR-14 Soak and memory.** A soak scenario per long-running flow (avatar, notification publish, social link and unlink, e-mail change, GraphQL errors, outbox relay, mail relay) asserts bounded memory. (UR-NFR-10, #554)
- **NFR-15 Secrets.** Sealed per environment, none in git or the image (secret scan), a rotation register in the docs. (UR-NFR-10b)
- **NFR-16 Data isolation.** The `users` database and login are used only by this service; a compose test proves the login cannot open another database. (UR-NFR-11)
- **NFR-17 Architecture and docs.** Every crate belongs to one layer of `architecture.toml`; `workspace.dsl` passes `make validate-architecture-model`; docs pass `make docs-check`. (UR-NFR-12)
- **NFR-18 Governance.** Make targets only, hooks never bypassed, protected changes labelled, skill triage recorded per story. (UR-NFR-13)
- **NFR-19 Test lanes.** Unit, integration, e2e, Schemathesis and load lanes stay binding, and the mutation lane runs on demand and on a schedule (decision of 2026-12-20); a deployed subset never replaces a full suite. (UR-NFR-14)
- **NFR-20 Retention.** Dead-letter topics keep messages ≥ 14 days (topic config in compose and in the deploy topic manifests). (UR-NFR-15 in part)
- **NFR-21 Availability target.** 99.5 % over 30 days for sign-in and registration as the proposed SLO in the alert rules. (UR-NFR-16)
- **NFR-22 Deterministic e2e.** The cucumber run fails on any skipped step, uses fixed seeds and the fake clock, and is green in three consecutive runs.

## Product Scope

In scope: everything listed in the requirements above, delivered by the 82 stories of `epics.md` in one pull request on branch `claude/optimistic-lamport-kogqc1`.

Out of scope, with the reason:

| Item | Reason |
| --- | --- |
| Data migration from MongoDB (#602, #603, #612, A1-false stories) | The environments were emptied; there is no data. |
| Cluster, CNPG, Kafka, Valkey, Argo CD installation | Infrastructure repository. |
| Moving the in-app rate limiters to the gateway (UR-FR-24 rest) | The user decided to keep all in-app limiters for parity; a later change. |
| Exposure-ladder rehearsal and signed availability record (#613 rest), dark-promotion record (#614 rest), key sealing and rotation rehearsal (#611 rest) | Human and platform activities after merge. |
| Live egress probes, rolling restart in the cluster, 400-day audit storage (UR-NFR-04, -03, -15 rest) | Need the cluster; the PR ships the policies, values and chart tests. |
| Closing superseded PRs and obsolete issues (#341, #501, #504, #508, #582, #620 and the dropped stories) | A maintainer closes them after merge (OQ-14). |

### Feature-file ownership

| Story | Feature files (scenarios) |
| --- | --- |
| 2.13 | health_check (1) |
| 4.1 | signin (41), account_lockout (16), signin_story_1_1 (4), signin_story_1_2 (1) |
| 4.2 | token_refresh (27) |
| 4.3 | session_lifecycle (27), cookie_security (18) |
| 5.4 | oauth (38) |
| 7.2 | signin_story_2_2 (3) |
| 7.3 | two_factor_auth (57), signin_story_2_1 (2) |
| 8.1 | user_operations (55), user_two_factor_enabled (13) |
| 8.2 | user_graphql_operations (34) |
| 8.3 | profile_changes_without_password (36) |
| 9.1 | password_reset (5), graphql_password_reset (4) |
| 9.2 | password_reset_auth_integration (12) |
| 10.2 | passkey_input_validation (1) |
| 11.2 | oauth_social (4) |
| 11.3 | social_identity_linking (38) |
| 12.2 | user_avatar (18) |
| 13.2 | account_notifications (4) |
| 14.1 | security_headers (35), cors (17) |
| 14.2 | error_format (24), graphql_error_codes (18) |
| 14.3 | rate_limiting (49) |
| 14.4 | auth_gate (55), jwt_validation (34) |
| 14.5 | data_protection (20), input_validation (31) |
| 14.6 | user_localization (34), user_graphql_localization (12) |
| 14.7 | graphql_authentication (25) |

The 36 PHP files hold 813 scenarios, each file owned by exactly one story; story 16.5 runs them all. The tree on 2026-12-23 holds 43 files, 918 scenarios and 5,388 steps (`make e2e-tests`): the 36 PHP files, the 7 files added below and the scenarios added to existing files.

### Feature change register

Feature text may change only where a scenario asserts a PHP-only artefact. Analysis of the 36 files found none that must change at planning time: the two password-grant scenarios already assert `unsupported_grant_type` (#472 is closed on `main`); the scenarios that assert the absence of "MongoDB", "Symfony", "kernel", "container", "/var/www", ".php" and "ObjectId" pass as written against a Rust service. The register started empty; the rows below were added as stories needed them, and the register lists every file that differs from `main` (checked with `git diff --stat origin/main HEAD -- features`). A story that needs a change adds a row here (file, scenario, old text, new text, reason) in the same commit, and story 16.5 checks that the diff of `features/` against `main` equals the register.

| File | Scenario | Change | Reason |
| --- | --- | --- | --- |
| `health_check.feature` | Checking the health of the entire system | `I send a "GET" request to "/api/health"` becomes `GET request is sent to "/api/health"`; the file also keeps the template's three scenarios (cache, database, message broker down); the broker one expects 204 and no error text (owner decision of 2026-12-26). | The Bats test FR55(a) pins the template's file by its SHA-256 and fails until a maintainer updates the pin; the PHP scenario asserts the same 204 and runs through the template's step wording. |
| `access_token_gate.feature` (added) | all 20 | New file, no PHP counterpart. | Story 3.4 covers the access-token gate of the Rust service. |
| `api_docs.feature`, `graphql.feature`, `http_errors.feature` (added) | 2, 3 and 7 | New files, the template's features rewritten against the service routes. | Story 1.7 and 3.4 (the template files are rewritten, not PHP files). |
| `health_probes.feature` (added) | both | New file: liveness while a dependency is down, unreadable key material. | Story 2.13; moved out of `health_check.feature` for the hash pin above. |
| `text_input_nul.feature` (added) | all 20 | New file: text that holds U+0000 answers 422. | Bug fix commit dddcd6ab; no PHP counterpart. |
| `session_lifecycle.feature` (scenario added) | The code that confirmed 2FA is refused at sign-in as a replay | One scenario added; the PHP scenarios keep their text. | Commit c24cff49: the code of `POST /api/2fa/confirm` spends its time step (RFC 6238 section 5.2); a deliberate deviation recorded in `deviations.md`. |
| `data_protection.feature` | User response does not expose a database internal ID | The title, the user and the comment named MongoDB and now say "database". | The no-legacy gate scans `features/` (commit 8b150f90); there is no MongoDB. |
| `error_format.feature` | Error responses do not contain database details | The title and the user say "database", and the absent text is "PostgreSQL" instead of "MongoDB". | The same gate; the scenario still asserts that no storage name leaks. |
| `token_refresh.feature` | Concurrent token refresh; the error text check | A comment says "database operations" instead of "MongoDB operations", and the absent text is "PostgreSQL". | The same gate. |
| `profile_changes_without_password.feature` (added) | A code that served as the step-up of an e-mail change cannot complete a sign-in | New scenario: the TOTP code that confirmed an e-mail change is refused at the sign-in second step with 401. | The replay watermark fix of cfee523; no PHP counterpart. |
| `social_identity_linking.feature` (scenario added) | A password reset unlinks the provider accounts, which do not sign in as the account afterwards | One scenario added; the PHP scenarios keep their text. | The reset unlink fix of the security work: after a password reset the provider account is unlinked and a social sign-in answers 409 `social_identity_unlinked`; no PHP counterpart. |

## Traceability: issue mapping requirements

| Mapping id | PRD id | Stories |
| --- | --- | --- |
| UR-FR-01 | FR-1, FR-2 | 2.10, 2.11, 16.1, 16.2 |
| UR-FR-02 | FR-4 | 6.4 |
| UR-FR-03 | FR-5 | 3.3 |
| UR-FR-04 | FR-6 | 3.5, 7.1, 8.2, 10.1, 11.3 |
| UR-FR-05 | FR-7 | 3.5, 13.3 |
| UR-FR-06 | FR-7 | 3.5, 10.1, 13.3 |
| UR-FR-07 | FR-8 | 2.1 |
| UR-FR-08 | FR-9 | 2.1, 15.3 |
| UR-FR-09 | FR-10 | 2.1, 3.3 |
| UR-FR-10 | FR-11 | 2.2 |
| UR-FR-11 | FR-12 | 13.2 |
| UR-FR-12 | FR-13 | 2.3, 13.1 |
| UR-FR-13 | FR-14 | 2.6, 6.1 |
| UR-FR-14 | FR-15 | 2.2, 2.3, 13.5 |
| UR-FR-15 | FR-16 | 2.13 |
| UR-FR-16 | FR-17 | 1.5, 3.4 |
| UR-FR-17 | FR-18 | 2.9, 15.5 |
| UR-FR-18 | FR-19 | 2.9 |
| UR-FR-19 | FR-20 | 2.9, 13.4 |
| UR-FR-20 | FR-21 | 2.4, 4.1, 13.5 |
| UR-FR-21 | FR-22 | 2.8 |
| UR-FR-22 | FR-23 | 1.5, 2.10, 14.1 |
| UR-FR-23 | FR-24 | 2.7, 12.1, 12.2 |
| UR-FR-24 | FR-25 (gateway move deferred) | 2.12, 14.3 |
| UR-FR-25 | FR-26 | 2.3, 15.3 |
| UR-FR-26 | FR-27 | 15.2, 15.8 |
| UR-FR-27 | FR-28 | 15.7 |
| UR-FR-28 | FR-29 | 15.5 |
| UR-FR-29 | FR-30 | 15.6 |
| UR-FR-30 | FR-7 | 13.3, 15.3 |
| UR-FR-31 | FR-3 | 1.7, 16.5, 16.8 |
| UR-FR-32 | FR-31 | 5.1, 5.2, 5.3, 5.4 |
| UR-NFR-01 | NFR-4 | 15.1 |
| UR-NFR-02 | NFR-5 | 1.5, 13.5 |
| UR-NFR-03 | NFR-6 | 15.2, 15.7, 16.3 |
| UR-NFR-04 | NFR-7 | 15.4 |
| UR-NFR-05 | NFR-8 | 1.6, 16.4, 16.6 |
| UR-NFR-06 | NFR-9 | 1.3, 16.4 |
| UR-NFR-07 | NFR-10 | 16.4 |
| UR-NFR-08 | NFR-11 | 16.1, 16.4 |
| UR-NFR-08b | NFR-12 | 16.3 |
| UR-NFR-09 | NFR-13 | 16.4 |
| UR-NFR-10 | NFR-14 | 16.3 |
| UR-NFR-10b | NFR-15 | 15.4 |
| UR-NFR-11 | NFR-16 | 1.6 |
| UR-NFR-12 | NFR-17, FR-48 | 1.3, 16.7 |
| UR-NFR-13 | NFR-18 | every story (Constraints) |
| UR-NFR-14 | NFR-19 | 16.4 |
| UR-NFR-15 | NFR-20 (audit storage deferred) | 1.6, 2.3 |
| UR-NFR-16 | NFR-21 | 15.5 |
| UR-NFR-17 | FR-10 | 3.3 |
| UR-SEC-01 | FR-32 | 3.4, 14.4 |
| UR-SEC-02 | FR-33 | 3.2, 6.2, 8.2, 9.1 |
| UR-SEC-03 | FR-34 | 7.1, 7.3 |
| UR-SEC-04 | FR-25, FR-45 | 2.12, 9.1, 14.3 |
| UR-SEC-05 | FR-35 | 2.10 |
| UR-SEC-06 | FR-36 | 16.2 |
| UR-SEC-07 | FR-37 | 11.2, 11.3 |
| UR-SEC-08 | FR-31 | 5.2 |
| UR-SEC-09 | FR-38 | 3.5, 4.2 |
| UR-SEC-10 | FR-39 | 4.1 |
| UR-SEC-11 | FR-23 | 2.10, 14.1 |
| UR-SEC-12 | FR-40 | 6.3, 14.4 |
| UR-SEC-13 | FR-34 | 7.1 |
| UR-SEC-14 | FR-41 | 2.10, 5.2, 14.2 |
| UR-SEC-15 | FR-42 | 2.11 |
| UR-SEC-16 | FR-17, FR-19 | 1.5, 2.9 |
| UR-SEC-17 | FR-4 | 3.2, 6.4 |
| UR-SEC-18 | NFR-10 | 16.4 |
| UR-SEC-19 | FR-43 | 8.2 |
| UR-SEC-20 | FR-43 | 8.1, 8.3 |
| UR-SEC-21 | FR-33, FR-11 | 2.2, 3.2 |

Requirements of this PRD that come from the issue and the inventory rather than the mapping: FR-3 (AC 2), FR-44, FR-45, FR-46, FR-47, FR-53 (inventory parts B to G) and FR-48 to FR-52 (issue scope and AC 3 to 6); NFR-1 to NFR-3 and NFR-22 (template gates, AC 3).

### Issue acceptance criteria

| Issue criterion | PRD ids | Stories |
| --- | --- | --- |
| AC 1 REST and GraphQL behave as before; only intended change the password grant | FR-1, FR-2, FR-31 | 2.10, 2.11, 5.2, 16.1 |
| AC 2 all scenarios pass (813 PHP scenarios; 918 on 2026-12-23) | FR-3, NFR-22 | owners in the ownership table, 16.5 |
| AC 3 PHP unit and integration behaviour covered; template gates pass | FR-51, NFR-1, NFR-2, NFR-3 | every story, 16.8 |
| AC 4 open k8s issues met or deferred | FR-49 | 16.8 |
| AC 5 every security fix preserved with a test | FR-50 | owners in the UR-SEC rows, 16.8 |
| AC 6 FR/NFR gate, QA, CI green | FR-52 | 16.4, 16.8 |

## Disposition of every open issue and pull request

| # | Disposition | Where |
| --- | --- | --- |
| 341 | Superseded: PHP skill docs; the Rust repo has its own skills | 16.7; closed after merge |
| 451 | Met: protected configuration gated in CI | 1.3, 16.4 |
| 453 | Met: cargo-deny, cargo-audit, dependency review | 16.4 |
| 454 | Met: gitleaks on PRs and weekly | 16.4 |
| 456 | Met: contract gates that fail, base `main`, no auto-commit | 16.1, 16.4 |
| 458 | Met: release with SBOM, provenance and title gate | 16.4 |
| 459 | Met: Trivy on the CI-built image | 15.1, 16.4 |
| 501 | Superseded: no supervisor; heartbeat liveness instead | 15.1, 15.3 |
| 502 | Met: image-runtime test for web and worker, healthy and unhealthy | 15.1, 15.3 |
| 504 | Superseded: no DocumentDB | closed after merge |
| 508 | Superseded: PHP image diff moot; contract kept as NFR-4 | 15.1 |
| 531 | Met: idempotent consumers and atomic batch registration | 2.3, 6.4, 13.1 |
| 532 | Met: real readiness probe, non-root image | 2.13, 15.1 |
| 533 | Met: expiry predicates, reaper, timeouts | 2.1, 3.5, 13.3, 13.5 |
| 534 | Superseded: PHP guidance removed; docs describe the Rust stack | 16.7 |
| 535 | Superseded: Deptrac is PHP; every crate is in the architecture gate | 1.3, 16.7 |
| 536 | Met: Kafka with a transactional outbox | 2.2, 2.3, 13.1 |
| 554 | Met in the follow-up #624: a soak flow per listed feature, passed on 2026-12-22 (`evidence/gate-runs.md`); run on demand, not a PR gate | 16.3 |
| 571 | Met: `FRONTEND_BASE_URL` and CORS through the chart | 1.5, 2.10, 15.2 |
| 572 | Met in part: schema, indexes, guards, pooler rules on sqlx; ODM mechanics superseded | 2.1, 3.3, 3.5 |
| 573 | Met in part: umbrella of the Kubernetes work; the cluster rehearsals of #611, #613 and #614 are open, as are #608 and #615 | Epics 13, 15, 16 |
| 574 | Met: side effects idempotent after a lease takeover | 2.6, 13.1 |
| 582 | Superseded: PHP config-lockdown scripts; intent in NFR-9 | 1.3, 16.4 |
| 587 | Met: PostgreSQL 19 compose and CI, legacy guard | 1.6, 16.4 |
| 588 | Met: partial unique index and expiry replacement | 3.3, 3.5 |
| 589 | Met in part: guards and typed ids; League adapters superseded | 3.3, 3.5 |
| 590 | Met in part: pooler-safe statements and pagination parity; ORM paginator moot | 2.1, 6.3 |
| 591 | Superseded: Rust OpenFeature client | 2.8 |
| 592 | Superseded: parity is the cucumber suite plus mutation proof | 16.5, 16.8 |
| 593 | Met: schema design and conventions | 2.1, 3.3 |
| 594 | Met: expand-only migrations with a lint | 2.1 |
| 595 | Met: repositories on sqlx with pagination parity | 3.3, 3.5, 5.1, 10.1, 11.1 |
| 596 | Met: OAuth persistence behaviours | 5.1, 5.4 |
| 597 | Met: partial unique index on the normalised e-mail | 3.3 |
| 598 | Met: pending-2FA expiry by predicate and reaper | 3.5, 13.3 |
| 599 | Met: guards as conditional updates | 3.5 |
| 600 | Met: no session state under the pooler | 2.1 |
| 601 | Superseded: nothing to remove from ODM; no-legacy gate | 16.6 |
| 602 | Deferred permanently: no data to export | none |
| 603 | Deferred permanently: no data to rehearse | none |
| 604 | Met: production image, probes, keys | 1.5, 2.13, 15.1 |
| 605 | Met: Prometheus metrics, health, JSON logs | 2.9, 2.13 |
| 606 | Met: SMTP mail and AWS removal | 1.6, 2.6, 2.7 |
| 607 | Met: OpenFeature with GO Feature Flag | 2.8 |
| 608 | Met in part: chart, values, Tilt, route file, CORS, workflows; reviewer-gated promotion (acceptance criterion 4) does not exist and is owned by the cluster and repository owner | 15.2, 15.8, 16.4 |
| 609 | Met: workers and PreSync migrations | 2.1, 15.3 |
| 610 | Met: suites on PostgreSQL 19 | 16.5 |
| 611 | Met in part: key handling; human sealing and rotation rehearsal deferred | 1.5, 15.4 |
| 612 | Deferred permanently: A1-false only | none |
| 613 | Met in part: flags and lint; rehearsal and signed record deferred to platform | 15.6 |
| 614 | Met in part: budgets and egress policies; dark-promotion record deferred | 15.4, 16.3 |
| 615 | Met in part: post-deploy gate; the nightly lane against TEST does not exist and is owned by the cluster and repository owner | 15.7 |
| 616 | Met: operability pack | 2.9, 15.5 |
| 617 | Met: Valkey loss behaviour | 4.1, 13.5 |
| 618 | Met: redrive and DLQ retention | 2.3, 13.3 |
| 619 | Met in part: authentication audit events; the field names of the log collector and the 400-day archive are open | 2.9, 13.4 |
| 620 | Superseded: must not be merged; the rewrite replaces it | closed after merge |
