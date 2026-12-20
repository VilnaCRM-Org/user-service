# Test strategy: user-service (Rust rewrite, #621)

Standards followed: ISTQB Foundation and Advanced Test Analyst syllabi, ISO/IEC/IEEE 29119-2 (test processes) and 29119-3
(test documentation), OWASP API Security Top 10 2023, OWASP ASVS 4.0.3 level 2.

This is the strategy of the independent QA pass over pull request 622. The reference behaviour is, in this order:
the contract snapshots (`.github/openapi-spec/spec.yaml`, `.github/graphql-spec/spec`), the PHP parity features under
`features/`, `specs/621-rust-rewrite/prd.md` and the documented deviations in `specs/621-rust-rewrite/deviations.md`.
Related documents: [`test-plan.md`](test-plan.md), [`test-cases.md`](test-cases.md), [`test-report.md`](test-report.md).

## 1. Objectives

1. Show that the running service (the production image or binary, with real PostgreSQL, Valkey, Kafka, SMTP, an object
   store and the flag service) behaves as the contract and the PHP parity features say.
2. Find behaviour that the repository's own suites (unit, integration, the 877 Gherkin scenarios, Schemathesis, k6)
   do not detect: inconsistent answers between similar endpoints and between REST and GraphQL, leaking error bodies,
   wrong headers or cookie attributes, timing differences, races, replays, odd-input 5xx, duplicated or missing events
   and mails.
3. Fix the confirmed defects in the Rust code, test first, without touching protected configuration.

## 2. Scope

### In scope

| Area | Surface |
| --- | --- |
| Registration, batch registration, confirmation, resend | `POST /api/users`, `/api/users/batch`, `PATCH /api/users/confirm`, `POST /api/users/{id}/resend-confirmation-email` |
| Sign-in, lockout, sessions, refresh, sign-out | `/api/signin`, `/api/signin/2fa`, `/api/token`, `/api/signout`, `/api/signout/all` |
| Password change and reset, e-mail change | `PATCH`/`PUT /api/users/{id}`, `/api/reset-password[/confirm]` |
| Two-factor authentication and recovery codes | `/api/2fa/setup`, `/confirm`, `/disable`, `/recovery-codes` |
| Passkeys | `/api/passkeys/*` (six operations) |
| Avatars | `POST`/`DELETE /api/users/{id}/avatar`, `GET /api/avatars/{key}` |
| Social sign-in and linking | `/api/auth/social/{provider}[/callback]`, `/api/social-identities/{provider}/link` |
| OAuth 2 server | `/api/oauth/authorize`, `/api/oauth/token` |
| Users CRUD and authorization | `GET /api/users`, `GET`/`PUT`/`PATCH`/`DELETE /api/users/{id}` |
| GraphQL | `/api/graphql` (queries, mutations, errors, depth and complexity limits) |
| Health, docs, probes | `/api/health`, `/healthz`, `/ping`, `/api/docs` |
| Rate limits, cookies, security headers, CORS, content negotiation | Cross-cutting |
| Events and mails | Outbox to Kafka, mail relay to SMTP (Mailpit) |

### Out of scope

| Item | Reason |
| --- | --- |
| Real social providers, real SMTP provider, real Cloudflare R2 | Stand-ins (`provider-stub`, Mailpit, MinIO) are used; the adapters are tested against the protocol, not the vendor. |
| Real WebAuthn authenticators | A software authenticator is not part of the harness; passkey completion is tested with malformed and forged credentials and with the option documents, and the happy path is covered by the repository's unit tests. Recorded as a coverage gap in the report. |
| Kubernetes, Helm, Argo Rollouts, cosign, image scanning | Delivery gates of the repository (`make service-checks`, `make image-scan`). |
| Load and soak performance | `tests/Load` owns it; only latency-shape checks (timing side channels) are done here. |
| The four defects another worker is fixing | Valkey reconnect after a silent restart, Content-Type 415 of `PATCH`/`PUT /api/users/{id}`, replay of the TOTP code at `/api/2fa/confirm` (since fixed, see the deviation in `deviations.md`, case TFA-023), unknown fields on `PATCH`/`PUT`. Cases that touch them are tagged `KNOWN` and are not fixed here. |

## 3. Test levels

| Level | Owner | This pass |
| --- | --- | --- |
| Unit | Repository (`make unit-tests`, 100 % line and function coverage) | New failing unit test for every fix, written before the fix. |
| Integration (real PostgreSQL, Valkey) | Repository | New integration test where a fix touches persistence. |
| Acceptance (Gherkin, 877 scenarios) | Repository (`make e2e-tests`) | Must stay green; used as the PHP parity oracle. |
| System (black box, running stack) | This pass | A scripted Python harness (`tests/qa/`) drives the real stack through HTTP: functional, negative, security, concurrency and resilience cases. |
| Contract | Repository (Schemathesis, `oasdiff`, GraphQL diff) | Every response of the system level is also validated against the OpenAPI response schema of its operation. |

## 4. Risk analysis

Likelihood (L) and impact (I) are scored 1 (low) to 5 (high); the risk is L × I. Likelihood comes from complexity,
concurrency, number of external dependencies, the size of the PHP-to-Rust translation and past defects of this kind of
code. Impact comes from the effect on confidentiality (account takeover, enumeration), integrity (lost or duplicated
state) and availability.

| # | Feature area | L | I | Risk | Why |
| --- | --- | --- | --- | --- | --- |
| 1 | Sign-in, lockout, session, refresh rotation | 4 | 5 | 20 | Race-sensitive single-use guards; account takeover if wrong; Valkey dependency (fail closed). |
| 2 | Two-factor, recovery codes, step-up for profile changes | 4 | 5 | 20 | Replays, double use of a code, rotating state, encrypted secrets. |
| 3 | Authorization of users CRUD (BOLA, BFLA, mass assignment) | 3 | 5 | 15 | Owner-only rules, service role, role claim handling (API1, API3, API5). |
| 4 | Password reset and e-mail change | 4 | 4 | 16 | Single-use tokens, enumeration, supersede rules, token binding. |
| 5 | OAuth 2 server (client credentials, code with PKCE, refresh) | 3 | 5 | 15 | RFC 6749/7636/9700 rules, redirect-URI matching, code replay. |
| 6 | Social sign-in and linking | 3 | 4 | 12 | State and PKCE handling, auto-link rules, provider-controlled data. |
| 7 | Passkeys | 3 | 4 | 12 | Challenge single use, enumeration through sign-in options. |
| 8 | Registration, batch, confirmation, resend | 3 | 4 | 12 | Unique e-mail under concurrency, token binding, backoff schedule, 100-item batch. |
| 9 | Input validation (all bodies) | 4 | 3 | 12 | Many fields, NUL bytes, Unicode, length boundaries; 5xx on odd input. |
| 10 | Error format, headers, cookies, CORS | 3 | 3 | 9 | Contract-wide, easy to get subtly wrong in one handler. |
| 11 | GraphQL (REST parity, limits, introspection) | 3 | 4 | 12 | A second interface over the same rules; error-code parity. |
| 12 | Avatars | 3 | 3 | 9 | Image parsing, size limits, S3 dependency (503), content sniffing. |
| 13 | Events and mails (outbox, relay, idempotent consumer) | 3 | 4 | 12 | At-least-once delivery; duplicates and losses are invisible to the HTTP status. |
| 14 | Rate limits | 2 | 3 | 6 | Keys and windows per limiter; `Retry-After`. |
| 15 | Health and probes | 2 | 3 | 6 | Dependency failure reporting. |

Test effort is allocated in proportion to the risk: areas with risk of 15 or more get state-transition, concurrency and
security cases in addition to the boundary and equivalence cases; areas with risk from 9 to 14 get the boundary,
equivalence and contract cases; areas below 9 get the equivalence and contract cases.

## 5. Test techniques per risk

| Technique | Applied to |
| --- | --- |
| **Equivalence partitioning** | Every request field: valid class, missing, `null`, empty, whitespace only, wrong JSON type, over-long, bad format, NUL, Unicode (BMP, astral, combining, right-to-left), injection strings. |
| **Boundary value analysis** | Lengths (`initials` 1/255/256, `password` 7/8/64/65, `email` 254/255/256, `label` 100/101, `challengeId` 255/256), batch size (0, 1, 100, 101), `itemsPerPage` and `page` (0, 1, max, max+1, negative), TOTP window (current, previous, two back, one ahead), token expiry edges, avatar byte and pixel limits. |
| **Decision tables** | Sign-in outcome (known/unknown e-mail × confirmed × password right/wrong × locked × 2FA × Valkey up/down), profile update step-up (field changed × sign-in age × 2FA state × code kind), user authorization (anonymous, own, other, service, expired, tampered), social callback (state valid × email verified × account exists × confirmed × linked). |
| **State-transition testing** | Account (`unconfirmed` → `confirmed` → deleted, e-mail change pending → applied or superseded), session (active → refreshed → revoked or expired), refresh token (active → rotated → grace reuse → reuse detected → family revoked), 2FA (off → pending setup → enabled → disabled, recovery code unused → used, TOTP step advances), e-mail change (requested → superseded or consumed), password reset (requested → used or expired), OAuth authorization code (issued → exchanged once → replay revokes), pending sign-in (issued → completed or expired). Invalid transitions are tested explicitly. |
| **Pairwise testing** | Request header combinations (Content-Type × Accept × Authorization × Origin × Cookie) on a representative operation per family; sign-in option combinations (`rememberMe`, 2FA, confirmed, locked). |
| **Error guessing** | Duplicate keys in JSON, trailing garbage, invalid UTF-8, BOM, huge numbers, deep nesting, `Content-Length` mismatches, path traversal and encoded slashes in path parameters, upper and lower case UUIDs, e-mail case and `+` tags, IDN addresses, replaying an old token after a state change. |
| **Security testing** | OWASP API Top 10 2023: API1 BOLA (all `{id}` routes with another user's id), API2 broken authentication (tokens: none, expired, tampered, `alg=none`, wrong key, wrong issuer or audience, revoked session, deleted user), API3 property-level authorization (mass assignment of `roles`, `confirmed`, `id`), API4 resource consumption (body size, batch size, GraphQL depth and complexity, pagination, hashing cost), API5 BFLA (`ROLE_SERVICE` only operations), API6 sensitive business flows (registration, reset, resend), API7 SSRF (provider base URL, redirect URIs), API8 misconfiguration (headers, CORS, verbose errors, docs exposure), API9 inventory (undocumented routes and methods), API10 unsafe consumption (provider responses). ASVS 4 L2: V2 (passwords, lockout, MFA, recovery), V3 (session), V4 (access control), V5 (validation), V7 (logging, no secrets), V8 (data protection, cache headers), V13 (API), V14 (configuration, headers). |
| **Concurrency and race testing** | Parallel registration of one e-mail (one 201), parallel sign-in at the lockout threshold, concurrent refresh with one token (one winner, grace rule), double confirmation, double use of a recovery code, double use of a TOTP code, double reset-token use, concurrent e-mail-change requests, parallel resend. |
| **Idempotency and replay** | `DELETE`, sign-out twice, confirm twice, reset twice, refresh with a rotated token, authorization-code replay, retry of `POST /api/users` with the same body. |
| **Resilience and dependency failure** | Stopping Valkey (sign-in fails closed with 503 and `Retry-After`, health 500), Kafka (requests still succeed, outbox keeps the events, relay catches up), SMTP (mails stay queued and are sent after recovery), object store (avatar upload 503, serve 503), PostgreSQL (health 500, no stack traces), flag service (requests never fail). |
| **Contract conformance** | The response status, content type, header and body of every case are checked against the OpenAPI schema of the operation (35 operations), and the GraphQL answers are checked against the schema. The exception is a case that passes `contract=False` because it sends a malformed or out-of-contract request on purpose: it asserts the status and the problem format only. |
| **Timing analysis** | Sign-in and reset for existing and unknown e-mail, wrong password for a confirmed and an unconfirmed account, repeated 20 times; the medians are compared. |
| **Log and secret review** | The service logs are grepped after the run for the passwords, tokens, codes and e-mail addresses that the harness used. |

## 6. Entry and exit criteria

### Entry

- The branch builds with `cargo build --release --locked`.
- `make help` lists the targets; the compose project starts and every health check is green; the migrations are applied.
- The contract snapshots and the parity features are readable and the reference documents above are final.

### Exit

- Every case of `test-cases.md` that can be automated has been executed against the running stack and its result is
  recorded in `test-report.md`.
- No open defect of severity S1 or S2 that is not either fixed or explicitly reported (with the reason it was not fixed).
- Every fix has a test that failed before the fix and passes after it.
- Before each push: `make lint-code`, `make lint-rustdoc`, `make architecture`, `make routes-drift`, `make validate-contract-snapshots` (when the contract changed), `make tests-with-coverage` (100 % lines and functions) and `make e2e-tests` (all 877 scenarios) pass.
- Gaps (what was not tested and why) are listed in the report.
- This QA pass is one of the exit criteria of the pull request, not all of them: the requirements still PARTIAL in the
  requirement matrix (FR-9, FR-10, FR-28, FR-45, FR-50, FR-52, NFR-2, NFR-14) and the mutation run of the final head are tracked in
  `specs/621-rust-rewrite/evidence/` and the pull request description.

## 7. Environments

| Environment | Description |
| --- | --- |
| QA stack | The compose project of the load-test environment (`docker-compose.yml` plus `docker-compose.load_test.override.yml`) with a QA override (`tests/qa/docker-compose.qa.yml`): the `prod` runtime image with the binary built on the host in this cloud environment, PostgreSQL 19, Valkey 9, Kafka 4, Mailpit, MinIO, GO Feature Flag, the provider stub, the `outbox-relay` and `mail-relay` workers. A second application container with the production default rate limits (`app-rl`) serves the rate-limit cases; the main application container has the limits lifted so that functional cases do not trip them. |
| Unit and integration | The compose backing services of `make setup-test-db`, as the repository's gates use them. |

Cloud notes: `dockerd` is started by hand; Docker Hub can answer 429 (retried, and a mirror is used for the Python
image); the build container can fail TLS through the proxy, in which case the binary is built on the host with
`--locked` and packaged like the `prod` stage, and the report says which way was used.

## 8. Tools

Python 3 with `requests`, `cryptography`, `PyJWT` and `jsonschema` (harness, contract validation, JWT forging, a TOTP
implementation written with `hmac`); Mailpit HTTP API (mail assertions); `psql` and `docker exec` (state inspection,
dependency failure injection); `docker compose logs` (secret scan); the repository's `make` targets for every gate.

## 9. Defect classification

### Severity

| Level | Definition |
| --- | --- |
| S1 critical | Account takeover, authentication or authorization bypass, secret or personal data disclosure, data loss, remote crash. |
| S2 major | A contract or parity violation that breaks a documented flow, a replay or race that violates a single-use rule, an unhandled 5xx on user input, user enumeration. |
| S3 minor | Wrong status or error body on an edge input, a missing or wrong header or cookie attribute, inconsistent REST and GraphQL behaviour without a security effect. |
| S4 cosmetic | Wording, ordering of fields, documentation drift without behavioural effect. |

### Priority

| Level | Definition |
| --- | --- |
| P1 | Fix before merge. |
| P2 | Fix in this pass if it is small and safe. |
| P3 | Report, schedule later. |

### Classification of a finding

1. Reproduce with a minimal request and capture the response.
2. Compare with the contract, then with `features/` and `deviations.md`. If PHP behaves the same, the finding is
   recorded as **by design** with the evidence and is not changed.
3. Otherwise it is a defect: it gets an ID (`D-nn`), a severity and a priority, a failing test and a fix, or it is
   reported with the reason it is not fixed (protected configuration, one of the four known defects, or a design
   decision that belongs to a maintainer).

## 10. Test data and idempotence

Every case creates its own accounts with unique e-mail addresses (`qa-<run>-<n>@example.test`) so that cases are
independent and can run in parallel, except for the cases that need an empty mailbox, which are run in a serial phase.
Passwords satisfy the policy (8 to 64 characters, one digit, one upper-case letter). The service role token is minted
with the private key of the stack's key volume. The harness never changes the repository's configuration.
