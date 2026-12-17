# Passkey Authentication

The API supports username-first WebAuthn passkey flows for account sign-up,
authenticated passkey enrollment, and passkey sign-in.

## Configuration

Set these environment variables for every deployed origin that will call the
browser WebAuthn APIs:

- `PASSKEY_RP_ID`: relying party id, usually the registrable domain such as
  `app.example.com` or `example.com`.
- `PASSKEY_RP_NAME`: relying party display name shown by authenticators.
- `PASSKEY_ALLOWED_ORIGINS`: comma-separated origins allowed in WebAuthn client
  data, for example `https://app.example.com,https://admin.example.com`.
- `PASSKEY_TIMEOUT_SECONDS`: browser ceremony timeout returned in public key
  options; must be greater than `0` and no more than `600`.
- `PASSKEY_CHALLENGE_TTL_SECONDS`: server-side TTL for stored WebAuthn
  challenges; must be greater than `0` and no more than `600`.
- `PASSKEY_PRODUCTION_TRAFFIC_ENABLED`: production-only release flag for
  passkey REST and GraphQL traffic.
- `PASSKEY_PRODUCTION_MONITORING_READY`: production-only readiness flag for
  the required passkey dashboard and alert controls.

In `prod`, `PASSKEY_RP_ID` must be a registrable public host name and cannot be
an IP address, localhost, single-label host, or Public Suffix List entry. Every
allowed origin must use HTTPS, and each allowed origin host must match the
relying party id or one of its subdomains. Wildcards, origin paths, query
strings, fragments, and non-local HTTP origins are rejected during configuration
loading.
The production RP ID check uses `config/passkey/public_suffix_list.dat`; refresh
that file from the official Public Suffix List source with
`make update-public-suffix-list` when browser suffix rules change.

MongoDB stores passkey credential records in `passkey_credentials` and
short-lived ceremony state in `passkey_challenges`. Before enabling production
traffic, run `make passkey-production-readiness` in the production runtime with
the production environment variables and target database. The command updates
MongoDB indexes and asserts all required indexes exist: the unique
`passkey_credentials.credential_id` index, the `passkey_credentials.user_id`
lookup index, the `passkey_challenges.{purpose,user_id}` lookup index, and the
`passkey_challenges.expires_at` TTL index with `expireAfterSeconds=0`. These
indexes must be full, visible, non-sparse, non-partial, default-collation
indexes; readiness fails matching key patterns that use `sparse`, `hidden`,
`partialFilterExpression`, or custom `collation` options.

## Sign-Up Flow

1. Client calls `POST /api/passkeys/signup/options` with `email`, `initials`,
   and optional `displayName`.
2. Client parses the returned `public_key` WebAuthn JSON, then passes the parsed
   options to `navigator.credentials.create()`.
3. Client calls `POST /api/passkeys/signup/complete` with `challengeId`,
   optional `label`, optional `rememberMe`, and the WebAuthn credential JSON.
4. The completion handler verifies attestation, creates the user, stores the
   passkey credential, issues access and refresh tokens, and sets the auth
   cookie.

The options endpoint returns a conflict when the submitted email is already
registered, matching the existing registration behavior. If two sign-ups for the same email
race past that check, the unique email index rejects the second user and the
completion endpoint answers the same `409` conflict; the credential saved for it
is rolled back. The completion endpoint re-checks the email and returns a conflict if it was registered after
options were issued.

Registration options require discoverable credentials. This keeps later
email-first passkey sign-in from exposing stored credential descriptors while
still allowing the browser to select the user's credential.

## Authenticated Enrollment

1. Authenticated client calls `POST /api/passkeys/register/options` with an empty
   JSON object.
2. Client parses the returned `public_key` WebAuthn JSON, then passes it to
   `navigator.credentials.create()`.
3. Client calls `POST /api/passkeys/register/complete` with `challengeId`,
   optional `label`, and the WebAuthn credential JSON.
4. The completion handler verifies attestation and stores the passkey for the
   current user.

Existing passkey credential IDs are excluded from the registration options so
authenticators can reject duplicate enrollment when supported.

Registration options require discoverable credentials for the same privacy
reason as sign-up: sign-in options do not reveal user-specific credential
descriptors.

## Sign-In Flow

1. Client calls `POST /api/passkeys/signin/options` with `email` and optional
   `rememberMe`.
2. Client parses the returned `public_key` WebAuthn JSON, then passes it to
   `navigator.credentials.get()`.
3. Client calls `POST /api/passkeys/signin/complete` with `challengeId` and the
   WebAuthn credential JSON.
4. The completion handler verifies assertion, updates the stored credential
   record and counter, then either issues tokens/cookie or returns
   `2fa_enabled` with a `pending_session_id` when the user requires TOTP.

A passkey-only account, one created by passkey sign-up, has no known password
until the user sets one (`User.hasPassword` is `false`): the stored password is
a random hash that is never disclosed. Such an account can use set-password,
and the last-sign-in-method guard counts it as having no password.

Users without a passkey should keep using the existing password sign-in and
password reset flows. A failed passkey challenge does not remove password-based
fallback.

Passkey sign-in options intentionally return an empty `allowCredentials` array
for both known and unknown emails. Registered passkeys therefore must be
discoverable credentials.

## Security Considerations

### Account pre-hijacking

Passkey sign-up creates the account from an e-mail address that is not yet
verified, so an attacker could complete sign-up with a victim's address and
enrol the attacker's own passkey on the unconfirmed account. To make sure such
a passkey cannot outlive the real owner taking the account over, confirming a
password reset (`POST /api/reset-password/confirm` or the matching GraphQL
mutation) deletes every passkey credential of that user in the same flow that
saves the new password, revokes all sessions (`SignOutAllCommand` with the
`password_reset` reason) and clears the account lockout counters.

After a reset the user signs in with the new password and enrols a fresh
passkey from the authenticated enrollment flow. The deletion is covered by unit
tests, an integration test against MongoDB and the Behat scenario "Confirming a
password reset removes passkeys registered before the reset", which asserts that
passkey sign-in answers `401` after the reset.

### Account lockout

Passkey sign-in honours the same account lockout as password sign-in. After the
credential and its owner are resolved, and before the assertion is verified or
the signature counter is advanced, `PasskeyAccountLockoutValidator` asks
`AccountLockoutProviderInterface` whether the owner's normalized e-mail is
locked. A locked account is rejected with the password flow's `423 Locked`
response (`Account temporarily locked` with a `Retry-After` header) and the same
`publishLockedOut` event, so a passkey is not a way around a lockout.

The lock is only reported after an unknown credential has already been rejected
with the generic `401 Invalid passkey credential.`, so it cannot be used to find
out which e-mails exist: the sign-in options endpoint answers identically for
known and unknown e-mails, and only a caller who holds a registered credential id
can reach the lockout check.

Failed passkey assertions do not count toward the lockout. The failure counter
exists to slow down password guessing; a WebAuthn assertion cannot be guessed,
and counting failures would only let anyone who knows a credential id lock the
owner out. Failures are still published as `invalid_passkey` sign-in failure
events for monitoring. A successful passkey sign-in does not
clear the password failure counters, which expire on their own. The behaviour is
covered by unit tests of the validator and the sign-in handler and by an
integration test against Redis and MongoDB.

### Account deletion

Deleting a user (`DELETE /api/users/{id}` or the matching GraphQL mutation) also
deletes every passkey credential of that user through
`PasskeyCredentialRepositoryInterface::deleteByUserId` in `DeleteUserCommandHandler`,
so no credential outlives its account. The deletion is covered by a unit test of
the handler and an integration test against MongoDB that also checks the
credentials of other users stay untouched.

### Logging

Passkey event-dispatch failures log the exception (`SensitiveDataRedactingLogger`,
which wraps the default logger and every channel logger, reduces a throwable to its class, file and
line and drops its message) and, where available, the `user_id`.
IP addresses and user agents are not written to application logs by the passkey
flows.

## Migrating Existing Users

Passkeys are an opt-in addition to password sign-in; no existing user is forced
to change how they authenticate.

- **Opt-in enrolment:** existing users keep signing in with their password (or
  OAuth) and add a passkey from the authenticated enrollment flow
  (`POST /api/passkeys/register/options` and `/register/complete`). Users
  without a passkey are unaffected.
- **No data backfill:** no migration or backfill job is needed. Existing `users`
  documents are not modified, and the `passkey_credentials` and
  `passkey_challenges` collections start empty.
- **Indexes:** before enabling passkey traffic run
  `php bin/console doctrine:mongodb:schema:update --skip-search-indexes`
  (`make passkey-production-readiness` runs it and then asserts the passkey
  prerequisites). It creates the TTL index on `passkey_challenges.expires_at`
  and the unique index on `passkey_credentials.credential_id`.
- **Rollback:** disabling passkey traffic leaves stored credentials in place;
  password sign-in and password reset keep working throughout.

## Frontend Notes

The `public_key` response is WebAuthn JSON with base64url-encoded binary
fields, not the final `PublicKeyCredentialCreationOptions` or
`PublicKeyCredentialRequestOptions` object required by browser APIs. Parse it
before starting the browser ceremony:

```js
const signupOptions = await fetch('/api/passkeys/signup/options', request).then(response =>
  response.json()
);
const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(signupOptions.public_key);
const credential = await navigator.credentials.create({ publicKey });
```

```js
const signInOptions = await fetch('/api/passkeys/signin/options', request).then(response =>
  response.json()
);
const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(signInOptions.public_key);
const credential = await navigator.credentials.get({ publicKey });
```

For browsers without `PublicKeyCredential.parseCreationOptionsFromJSON()` or
`PublicKeyCredential.parseRequestOptionsFromJSON()`, convert the base64url
fields to `ArrayBuffer` values before calling `navigator.credentials.create()`
or `navigator.credentials.get()`. Creation options need `challenge`, `user.id`,
and each `excludeCredentials[].id` converted. Request options need `challenge`
and each `allowCredentials[].id` converted.

The credential returned by the browser should be submitted as WebAuthn JSON.
Use `credential.toJSON()` when available, or serialize `id`, `rawId`, and binary
response members as base64url strings before submitting completion requests.

GraphQL clients can use the matching passkey auth mutations on `AuthPayload`.
The `credential` input and `publicKey` output use API Platform's `Iterable`
scalar so WebAuthn browser JSON can be passed without flattening.

The generated GraphQL contract exposes these passkey mutation field names:

- `passkeySignUpOptionsUser(input: passkeySignUpOptionsUserInput!)`
- `passkeySignUpCompleteUser(input: passkeySignUpCompleteUserInput!)`
- `passkeySignInOptionsUser(input: passkeySignInOptionsUserInput!)`
- `passkeySignInCompleteUser(input: passkeySignInCompleteUserInput!)`
- `passkeyRegistrationOptionsUser(input: passkeyRegistrationOptionsUserInput!)`
- `passkeyRegistrationCompleteUser(input: passkeyRegistrationCompleteUserInput!)`

Sign-up options:

```graphql
mutation PasskeySignUpOptions($input: passkeySignUpOptionsUserInput!) {
  passkeySignUpOptionsUser(input: $input) {
    user {
      challengeId
      publicKey
    }
  }
}
```

```json
{
  "input": {
    "email": "person@example.test",
    "initials": "PE",
    "displayName": "Person Example"
  }
}
```

Sign-up completion:

```graphql
mutation PasskeySignUpComplete($input: passkeySignUpCompleteUserInput!) {
  passkeySignUpCompleteUser(input: $input) {
    user {
      accessToken
      refreshToken
      credentialId
    }
  }
}
```

```json
{
  "input": {
    "challengeId": "01J00000000000000000000000",
    "credential": {
      "id": "credential-id",
      "rawId": "credential-raw-id",
      "type": "public-key",
      "response": {}
    },
    "label": "Work laptop",
    "rememberMe": true
  }
}
```

Sign-in options:

```graphql
mutation PasskeySignInOptions($input: passkeySignInOptionsUserInput!) {
  passkeySignInOptionsUser(input: $input) {
    user {
      challengeId
      publicKey
    }
  }
}
```

```json
{
  "input": {
    "email": "person@example.test",
    "rememberMe": true
  }
}
```

Sign-in completion:

```graphql
mutation PasskeySignInComplete($input: passkeySignInCompleteUserInput!) {
  passkeySignInCompleteUser(input: $input) {
    user {
      accessToken
      refreshToken
      pendingSessionId
    }
  }
}
```

```json
{
  "input": {
    "challengeId": "01J00000000000000000000000",
    "credential": {
      "id": "credential-id",
      "rawId": "credential-raw-id",
      "type": "public-key",
      "response": {}
    }
  }
}
```

Authenticated registration options:

```graphql
mutation PasskeyRegistrationOptions($input: passkeyRegistrationOptionsUserInput!) {
  passkeyRegistrationOptionsUser(input: $input) {
    user {
      challengeId
      publicKey
    }
  }
}
```

```json
{
  "input": {}
}
```

Authenticated registration completion:

```graphql
mutation PasskeyRegistrationComplete($input: passkeyRegistrationCompleteUserInput!) {
  passkeyRegistrationCompleteUser(input: $input) {
    user {
      credentialId
    }
  }
}
```

```json
{
  "input": {
    "challengeId": "01J00000000000000000000000",
    "credential": {
      "id": "credential-id",
      "rawId": "credential-raw-id",
      "type": "public-key",
      "response": {}
    },
    "label": "Work laptop"
  }
}
```

## Load And Performance Verification

The repeatable k6 coverage targets the server-side start-ceremony paths:

- `passkeySignupOptions`: `POST /api/passkeys/signup/options`
- `passkeySigninOptions`: `POST /api/passkeys/signin/options`
- `passkeyRegistrationOptions`: `POST /api/passkeys/register/options`

The load profiles in `tests/Load/config.json.dist` and
`tests/Load/config.prod.json` require `checks` above `99%`, p99 under `1500ms`
for smoke and average, p99 under `3000ms` for stress, and p99 under `5000ms`
for spike.

Use these documented targets when validating the passkey runtime path:

```bash
make load-tests
make smoke-load-tests
make average-load-tests
make stress-load-tests
make spike-load-tests
make execute-load-tests-script scenario=passkeySignupOptions
make execute-load-tests-script scenario=passkeySigninOptions
make execute-load-tests-script scenario=passkeyRegistrationOptions
```

The load-test make targets start the isolated load-test stack and run
`make setup-load-test-db` before executing k6. The setup creates collections and
standard MongoDB indexes, skips search-index processing because this service has
no mapped search indexes, seeds the OAuth client, and ensures JWT keys exist.
Pull-request CI runs `make smoke-load-tests`. The full suite (`make load-tests`:
smoke, average, stress, and spike profiles, including the passkey option
scenarios) runs nightly and on manual `workflow_dispatch` of the Load testing
workflow.
The load-test compose file defaults to a digest-pinned MongoDB 8.0 image; local hosts that
cannot run MongoDB 8 can override the whole image reference, for example
`MONGODB_IMAGE=mongo:7.0.48@sha256:41e8195b2791692695e1dc9bd21cd51d0a3af05fff8ace9304a5c1acf94f1ae1 make load-tests`, without changing the target.

Full sign-up, registration, and sign-in completion require browser-created
WebAuthn attestation or assertion payloads. k6 does not provide an authenticator,
so completion is covered by integration tests and the manual browser evidence in
`specs/passkey-authentication/`.

## Operations And Monitoring

Passkey endpoints use the existing API metrics and logging path. The
`ApiEndpointBusinessMetricsSubscriber` emits `EndpointInvocations` EMF metrics
with operation names such as `passkey_signup_options_http`,
`passkey_signup_complete_http`, `passkey_register_options_http`,
`passkey_register_complete_http`, `passkey_signin_options_http`, and
`passkey_signin_complete_http`.

Schemathesis exercises the passkey completion operation ids with schema-valid
positive payload generation for invalid-challenge coverage. Completion success
responses require browser-created WebAuthn credentials, so they are covered by
integration tests with deterministic command-bus fixtures and by the sanitized
browser evidence.

Monitor these passkey signals:

- p95 and p99 latency for every passkey REST operation and matching GraphQL
  mutation.
- Request throughput for options endpoints, because each options request stores
  a short-lived challenge.
- 5xx rate above `1%` for five minutes.
- 401, 409, and 422 spikes above normal baseline after a deploy.
- Count of active `passkey_challenges` compared with
  `observed_options_rps * PASSKEY_CHALLENGE_TTL_SECONDS`.
- Count of expired `passkey_challenges` where `expires_at` is older than now;
  any sustained backlog indicates TTL index drift or MongoDB TTL monitor delay.
- `passkey_credentials.credential_id` unique-index conflicts.
- Sign-in completion outcomes, including the existing `2fa_enabled=true` branch.

Alerting expectations:

- Page on passkey 5xx rate above `1%` for five minutes or p99 above `5000ms`
  for ten minutes.
- Page when expired challenge backlog stays non-zero for two TTL windows.
- Open an urgent ticket when 401/422 rates triple after a release, because that
  usually points to RP ID, allowed-origin, timeout, or browser JSON drift.
- Treat credential duplicate conflicts as warning-level unless they spike after
  a deployment.

Runbook:

1. Check service health and MongoDB availability first.
2. Confirm `PASSKEY_RP_ID`, `PASSKEY_RP_NAME`,
   `PASSKEY_ALLOWED_ORIGINS`, `PASSKEY_TIMEOUT_SECONDS`, and
   `PASSKEY_CHALLENGE_TTL_SECONDS` match the deployed frontend origins.
3. Check passkey operation metrics for latency, 5xx rate, and traffic changes.
4. Inspect `passkey_challenges` TTL-index health and expired backlog.
5. Inspect recent 401/422 response bodies for RP/origin, invalid challenge, and
   validation errors.
6. If passkey-only traffic is affected, keep password, OAuth, password reset,
   and TOTP flows available as fallback while the passkey incident is isolated.
7. Record remediation evidence in the PR or incident document, including the
   metric window, config values reviewed, and whether TTL cleanup recovered.

PR evidence collected on 2026-05-25 UTC:

- `passkeySignupOptions` smoke: `checks=100%`, p99 `1.17s`.
- `passkeySigninOptions` smoke: `checks=100%`, p99 `44.92ms`.
- `passkeyRegistrationOptions` smoke: `checks=100%`, p99 `65.03ms`.

Strict BMAD remediation evidence collected on 2026-06-01 UTC:

| Scenario                     | Checks | Smoke p99 | Average p99 | Stress p99 | Spike p99 |
| ---------------------------- | ------ | --------: | ----------: | ---------: | --------: |
| `passkeySignupOptions`       | 100%   |   48.21ms |     78.89ms |    89.48ms |  165.49ms |
| `passkeySigninOptions`       | 100%   |   357.2ms |     67.77ms |   115.23ms |    5.97ms |
| `passkeyRegistrationOptions` | 100%   |   108.6ms |    164.63ms |    73.29ms |  201.87ms |

The run used isolated Compose project `user-service-pr286-passkey-load`, the
MongoDB 7 load-test override, and the load-test database setup before executing
`tests/Load/execute-load-test.sh <scenario> true true true true` for each
passkey scenario.

Strict BMAD remediation also added API-level `/api/graphql` integration coverage
for passkey sign-up options, sign-in options, authenticated registration
options, completion response shapes, validation, conflict, unauthenticated
access, challenge replay, wrong-user registration, and duplicate credential
errors.

Production passkey traffic is guarded by two release flags:

- `PASSKEY_PRODUCTION_TRAFFIC_ENABLED`: keep `false` until the production
  monitoring controls below are implemented.
- `PASSKEY_PRODUCTION_MONITORING_READY`: set to `true` only after passkey
  latency, traffic, error-rate, active-challenge, expired-challenge, and
  TTL-index monitoring panels exist with alerts for p99 latency, 5xx rate, and
  expired challenge backlog.

In `prod`, passkey REST endpoints and passkey GraphQL mutations return `503`
while traffic is disabled, or while traffic is enabled without monitoring
readiness. The GraphQL gate inspects JSON bodies, raw GraphQL bodies, URL query
strings, form/multipart `operations` payloads, and URL-selected
`operationName` values. This keeps password, OAuth, password reset, and TOTP
fallback flows available while preventing production passkey traffic before the
required operational controls exist.

Run `make passkey-production-readiness` in the production runtime, with
production environment variables and the production database, before switching
either flag to `true`; the command updates MongoDB indexes and fails if required
passkey indexes or configuration prerequisites are missing. Required indexes must
be full, visible, non-sparse, non-partial, default-collation indexes.
