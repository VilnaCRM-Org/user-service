# Test plan: user-service (Rust rewrite, #621)

Companion of [`test-strategy.md`](test-strategy.md). The cases themselves are in [`test-cases.md`](test-cases.md), which is generated
from the executable harness in `tests/qa/` so that the document and the execution cannot drift apart. Results are in
[`test-report.md`](test-report.md).

## 1. Items under test and references

| Item | Reference |
| --- | --- |
| REST contract (35 operations) | `.github/openapi-spec/spec.yaml` |
| GraphQL contract | `.github/graphql-spec/spec` |
| PHP parity | `features/*.feature`, `specs/621-rust-rewrite/deviations.md` |
| Requirements | `specs/621-rust-rewrite/prd.md` (FR, NFR, UR-SEC), `epics.md` |

## 2. Approach, schedule and responsibilities

1. Phase 1: strategy, this plan, the executable case catalogue.
2. Phase 2: start the stack (`tests/qa/run-stack.sh up`), run `python3 tests/qa/run_qa.py`, record results.
3. Phase 3: triage every failure against the contract and the parity features; fix real defects test first.
4. Re-run the whole catalogue after the fixes and publish the report.

Cases run in two phases: parallel (a thread pool) and serial (mailbox counts, rate limits, dependency outages). Every case creates
its own accounts. The unit of execution is one case; a case passes when all its assertions hold. A case that cannot run in the
environment is `BLOCKED` with the reason; a case that exercises one of the four defects owned by another worker is tagged `KNOWN`.

Case ID prefixes: REG registration, BAT batch, CNF confirmation, RSD resend, SIN sign-in, LCK lockout, TOK access tokens, SES sessions
and refresh, OUT sign-out, TFA two-factor and recovery, USR users, PRF profile and password change, EML e-mail change, RST password
reset, OA OAuth, SOC social, PK passkeys, AVA avatars, GQL GraphQL, HDR/COR headers, cookies and CORS, ERR error format, HLT health,
RL rate limits, HTP HTTP edge cases, EVT/MAL events and mails, LOG logs.

## 3. Feature areas

For each area: objective, techniques (see the strategy for the definitions) and priority (from the risk ranking).

### 3.1 Registration and batch registration (P1)

- Objectives: an account is created once per normalised address, validated exactly as the contract and PHP say, the confirmation mail is sent once; the batch is service-only, bounded to 100, atomic and validated like a single registration.
- Techniques: equivalence partitioning and boundary values on `email` (254/255/256), `initials` (1/255/256, digits first, blank), `password` (7/8/64/65, digit, upper case); NUL, Unicode, injection strings; content-type and body-shape error guessing; race of 20 parallel registrations; decision table for batch authorization (none, user, service, forged); stored-hash check.
- Cases: `REG-*`, `BAT-*`.

### 3.2 Confirmation and resend (P1)

- Objectives: single-use token, bound to its address, expiry enforced by predicate, the resend backoff schedule, owner-only resend.
- Techniques: state transition (unconfirmed, confirmed), double confirm and parallel confirm, token fuzzing, expiry through a database edit, BOLA on the resend id.
- Cases: `CNF-*`, `RSD-*`.

### 3.3 Sign-in and lockout (P1)

- Objectives: uniform failure answers, cookie and token attributes, lockout at 20 failures for 900 s with `Retry-After`, atomic counting, no enumeration (status, body, timing).
- Techniques: decision table (known, unknown, wrong password, locked, 2FA), field matrix, parallel sign-in and parallel failures at the threshold, timing medians.
- Cases: `SIN-*`, `LCK-*`.

### 3.4 Access tokens, sessions and refresh (P1)

- Objectives: RS256 claims, issuer and audience validation, tamper resistance, session revocation, rotation with a 60 s grace window, reuse detection, hashed storage.
- Techniques: token forging (expired, `nbf`, wrong key, `alg=none`, HS256 confusion, missing and altered claims, deleted user, unknown session), state transition of the refresh token, parallel refresh, a 65 s wait for reuse detection, expiry by database edit.
- Cases: `TOK-*`, `SES-*`.

### 3.5 Sign-out (P2)

- Objectives: ends one or all sessions, clears the cookie with identical attributes, idempotence and race behaviour.
- Cases: `OUT-*`.

### 3.6 Password change and reset (P1)

- Objectives: step-up rules, old-password check, session revocation, single-use hashed reset tokens, opaque answers, limiter per address and per IP.
- Techniques: field matrix for PATCH and PUT, decision table, race of parallel changes and parallel token use, timing medians, token swap between flows.
- Cases: `PRF-*`, `RST-*`.

### 3.7 E-mail change (P1)

- Objectives: pending address, two mails, confirmation and cancellation by single-use tokens, supersede rule, uniqueness, step-up with 2FA and re-authentication.
- Techniques: state transition, parallel confirmation, token binding, stale session by database edit.
- Cases: `EML-*`.

### 3.8 Two-factor authentication and recovery codes (P1)

- Objectives: setup, confirmation (8 codes, other sessions revoked), second step, TOTP windows, replay, recovery code single use, regeneration with step-up, disable, encrypted secret and hashed codes.
- Techniques: state transition (off, pending, on, off), boundary values on the TOTP window (-3..+2), 5-attempt cap, parallel confirm, parallel use of one code, parallel regeneration.
- Cases: `TFA-*`.

### 3.9 Passkeys (P2)

- Objectives: option documents, challenge entropy and lifecycle, no enumeration through sign-in options, malformed completion refused, cross-purpose challenge refused.
- Techniques: field matrix for the six operations, forged credentials, expiry by database edit. A software authenticator is out of scope.
- Cases: `PK-*`.

### 3.10 Avatars (P2)

- Objectives: content sniffing, limits (bytes, dimensions, pixels), EXIF stripped, 512x512 WebP, hashed keys, owner-only, safe serving.
- Techniques: boundary values (31/32 px, 4096/4097 px, pixel count), polyglot and bomb files, multipart error guessing.
- Cases: `AVA-*`.

### 3.11 Social sign-in and linking (P1)

- Objectives: state and PKCE, flow-binding cookie, single-use state, no pre-hijack of unconfirmed accounts, Facebook e-mail never trusted, 2FA still required, link step-up.
- Techniques: decision table (verified, confirmed, linked), state replay, cross-provider state, provider-name fuzzing, against the provider stub.
- Cases: `SOC-*`.

### 3.12 OAuth 2 (client credentials, authorization code with PKCE, refresh) (P1)

- Objectives: RFC 6749, 7636 and 9700 behaviour: exact redirect URI match, PKCE enforcement and bounds, single-use codes, refresh rotation, client binding, error format and cache headers.
- Techniques: decision table of client type and grant, redirect URI attack list, PKCE length boundaries (42/43/128/129), parallel code exchange and refresh.
- Cases: `OA-*`. The stack enables `OAUTH_AUTHORIZE_IMPLICIT_CONSENT` because the default configuration refuses every authorization (no consent screen).

### 3.13 Users CRUD and authorization (P1)

- Objectives: owner-only item operations, own-record collections, service token never reads a person's record, deleted-user tokens refused, pagination rules, content negotiation, no secret in any representation.
- Techniques: authorization matrix (anonymous, own, other, service, expired, tampered), id fuzzing on every `{id}` operation, pagination boundary values.
- Cases: `USR-*`.

### 3.14 GraphQL (P1)

- Objectives: the same rules and messages as REST, owner-only access, depth 20 and complexity 500 limits, batch refusal, error format, NUL handling.
- Techniques: parity pairs (REST and GraphQL on the same input), limit boundary queries, malformed document and body fuzzing.
- Cases: `GQL-*`.

### 3.15 Health, docs and probes (P2)

- Objectives: readiness 204, liveness independent of dependencies, docs served, no management endpoint on the public port.
- Cases: `HLT-*`; dependency failure in `MAL-007`, `MAL-008`.

### 3.16 Rate limits (P2)

- Objectives: 429 problem document with `Retry-After`, limits per endpoint, no bypass by forged forwarding headers. Run on the second application container that keeps the production defaults.
- Cases: `RL-*`, `RST-007`, `AVA-011`.

### 3.17 Cookies, headers and CORS (P1)

- Objectives: security headers on every status, `Cache-Control: no-store`, cookie attributes, CORS credentials only for allowed origins, no wildcard.
- Cases: `HDR-*`, `COR-*`; error format `ERR-*`; HTTP edge cases `HTP-*`.

### 3.18 Events, mails and logs (P1)

- Objectives: one event per state change, published once, ids only; one mail per event, escaped, encrypted at rest; recovery after Kafka and SMTP outages; no secret in logs.
- Techniques: outbox and Kafka inspection, Mailpit assertions, dependency outage injection, log grep.
- Cases: `EVT-*`, `MAL-*`, `LOG-*`.

## 4. Pass and fail criteria

- A case passes when every assertion holds. A failure is triaged into: defect, by design (PHP parity or documented deviation, with evidence), known (owned by another worker), or test error (the case is corrected and re-run).
- The area passes when no S1 or S2 defect is open.

## 5. Suspension and resumption

The run is suspended when the stack is unhealthy (readiness fails for 30 s while no outage is being injected). It resumes after
`tests/qa/run-stack.sh down` and `up`. Dependency outage cases restore the dependency in a `finally` block.

## 6. Deliverables

`test-strategy.md`, `test-plan.md`, `test-cases.md` (generated), `test-report.md` (generated, with the defect register), the harness
under `tests/qa/`.
