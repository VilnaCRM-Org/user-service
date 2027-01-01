# Documented deviations from the PHP service

A deviation is a place where the Rust service is deliberately stricter than the PHP one and no PHP Behat or
PHPUnit test asserts the PHP behaviour. Where a PHP test asserts it, the Rust service matches PHP and is not listed.

## Two-factor confirmation spends the time step of its code (RFC 6238 section 5.2)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The code of `POST /api/2fa/confirm` and its time step | `verifyTotpForSetupOrFail` checks the code and leaves its step unspent "to the first sign-in", so the same six digits sign in once more while the step is in the window. | The step that the code matched becomes `last_accepted_totp_timestep` of the account, in the transaction that turns 2FA on (`TwoFactorEnrollment::enable`, under the row lock). The same code at sign-in, step-up or disable answers 401 `Invalid two-factor code.`; the code of the next step is accepted once. | RFC 6238 section 5.2 and the OWASP guidance forbid accepting a code twice. The value is set, not raised to the maximum of the old and new value: the old value belongs to a secret that is gone, and a stale pending sign-in that completed after a disable could leave it ahead of the new secret, so that the first sign-in with the confirmed secret failed for up to one step. The two PHP scenarios that confirm and sign in at once ("Complete 2FA enable and subsequent sign-in lifecycle", "2FA enable revokes other sessions then new sign-in requires 2FA") keep their wording; the step that produces the second-factor code after a confirm uses the code of the next time step, which the window accepts. |

## Story 2.1: the statement cache of the pool

| Area | Plan (FR-8, R7) | Rust | Why |
| --- | --- | --- | --- |
| sqlx statement cache | Off (`statement_cache_capacity(0)`), so that no named prepared statement reaches a transaction pooler. | Statement cache re-enabled behind PgBouncer ≥1.21 with `max_prepared_statements`, by owner decision of 2026-12-20. `DATABASE_STATEMENT_CACHE_CAPACITY` (default 100) sets the capacity, and the pooler must be PgBouncer 1.21 or later with `max_prepared_statements` at least that value. `0` is not a safe toggle through a transaction-mode pooler: sqlx then sends unnamed prepared statements, which PgBouncer does not track, and a burst of clients meets 08P01 and 26000. The configuration refuses `0` for a URL that goes through the pooler (startup and `service check-config`), and the integration suite carries a burst test that fails with `0` (`make integration-tests-pooler`); `0` is accepted only for a direct URL. | PgBouncer 1.21 and later tracks the protocol-level prepared statements of each client and prepares them again on the server connection that serves the next transaction, so the cache saves a parse and a plan per statement without session state in the service. The compose pooler runs 1.26.2 with `max_prepared_statements = 100`; the production `Pooler` is managed outside this repository, see `docs/operations.md`. |

## Story 8.1: profile update and password change

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| `newPassword` is `""` | The empty string is hashed and stored. | 422 with the length violation. | A stored empty password is never intended; no PHP test covers it. |
| `email` or `initials` is `""` in the GraphQL mutation | Accepted. | 422 with the not-blank violation. | The REST form already refuses it; the two interfaces now agree. No PHP test covers it. |
| A GraphQL mutation without a principal | Depends on the resolver. | `Access Denied.` | The same text as the other mutations; no PHP test asserts another one. |

The 400 body of a wrong current password carries the catalogue key `error.invalid-password` as its detail, which the
translation step renders in the language of the request (`Old password is invalid`, `Старий пароль невірний`), as PHP
does (`features/user_localization.feature`, `features/graphql_error_codes.feature`).

## Story 8.2: e-mail change

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| A token of a request that a newer request replaced | The token is simply unknown (the old request row is deleted), so the answer is the not-found one. | 409 `EMAIL_CHANGE_SUPERSEDED` ("The e-mail change request was superseded.") when the account's change sequence moved on. | The Rust request row survives until it is taken, so the cause can be told apart; no PHP test covers it. |
| The address is taken between the check and the write | The unique index raises and the call fails with a server error. | The write is refused by the unique index of `users.email`, the settlement runs again as an address taken by another account and answers 409 `EMAIL_ALREADY_REGISTERED` with the pending address dropped. | The same answer as the check gives. |

The language of these mails is in [the language of the mails](#the-language-of-the-mails-issue-671).

## The language of the mails (issue 671)

Issue 671 of 2026-12-30 asks for the language and for `lang` in the link. FR-14 and story 2.6 still hold for the English mails. They ask for the texts of PHP in both languages, "Welcome1" included, and the Ukrainian heading of a notice departs from that.

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The language of a mail | The default locale (`en`) for every mail: the event subscriber runs in the worker, where there is no request. The first Rust version did the same. | The language that `Accept-Language` chose for the request that caused the mail, English for an unknown or missing one. This holds for the confirmation mail, the mail and the notice of a password reset and the mails of an e-mail change. | A person who signs up in Ukrainian got an English mail. FR-47 asks for translated e-mails. |
| The link in a mail | `token` only. | `token`, then `lang` with the language of the mail (`en` or `uk`). The service does not read `lang`, and a link without it stays valid. | The page that the link opens can use the language of the mail. |
| The heading of a notice | "Welcome1", a fixed word of the template. | The catalogue text `notice.greeting`: "Welcome1" in English, "Вітаємо!" in Ukrainian. | No Ukrainian notice was ever sent, so the word had no translation. |
| The HTML of a mail | Names no language. | The outer table carries `lang`. | A screen reader and the translation of a mail client take the language from it. |

## Story 10.3: a failed passkey sign-in counts no failure toward the lockout

The epic text asks for the lockout to count failed passkey sign-ins. PHP does not: its passkey sign-in only reads `isLocked` and records no failure. The Rust rewrite follows PHP, so the passkey sign-in reads the lockout of the password sign-in and never counts toward it. The coordinator decided this on 2026-12-17.

## Story 14.1: security headers and CORS

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The status of the preflight of an origin that is not allowed | Only the absence of the CORS headers is asserted. | 200, as for an allowed origin, without the CORS headers. | `features/cors.feature` asserts the 200 of an allowed origin and, for an unlisted one, that no `Access-Control-Allow-Origin` of that origin is sent; no PHP test asserts its status. |

A preflight that asks for a header the API does not allow (`Content-Type`, `Authorization`, `X-Request-Id`, `X-Correlation-Id` are allowed) is a 400 with the body `Unauthorized header <name>`, as PHP gives it. The test environment of the scenarios allows the origin pattern of the PHP `.env.test`; the default configuration allows none.
## Text with the NUL character (U+0000)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| A string of a JSON body, a path parameter or a GraphQL string literal that holds U+0000 (`initials`, `displayName`, `label`, a token, a name inside a credential) | MongoDB stores the text as it comes, and no validator looks for the character, so the request succeeds. An e-mail address with it is refused by the `Email` constraint, as in Rust. | 422 problem with the violation `TEXT_CONTAINS_NUL` ("This value must not contain the null character.") that names the field. | PostgreSQL stores neither a `text` value nor a `jsonb` string with U+0000, so the write failed inside the database and the client got a bare 500. The API answers a validation error instead; no PHP test covers the input. |
| A `client_id` with U+0000 at the token endpoint | `invalid_client`. | `invalid_client` (unchanged: `ClientId` accepts letters, digits, `-`, `_` and `.` only). | The OAuth endpoints answer in the League format, not as a problem document. |

## OAuth clients: grants and the redemption of a code

| Area | PHP (League) | Rust | Why |
| --- | --- | --- | --- |
| A client whose list of grants is empty or NULL | May use every enabled grant. | May use no grant: the authorization endpoint and the token endpoint refuse it as `invalid_client` for every grant type. A stored client is not changed by any migration; an operator lists the grants of each client (`authorization_code`, `client_credentials`, `refresh_token`) before the upgrade. | A client created without a decision about its grants must not be able to mint tokens with a client-credentials request (SEC-05). The list of scopes keeps League's meaning (empty allows every scope). |
| A second redemption of an authorization code | `invalid_grant`; the access and refresh tokens of the first redemption stay valid. | `invalid_grant`, and the refresh tokens issued from the code, the tokens rotated from them and their access tokens are revoked. A refresh token carries the code in `oauth2_refresh_tokens.authorization_code`; a rotation passes it on. The revocation also covers a redemption that raced the replay. | RFC 6749 section 4.1.2 and RFC 9700 section 4.5 (PT-28). |

## Story 13.2: account notifications

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Social link and unlink | `SocialIdentityLinkedNotificationSubscriber` and its unlink twin send an e-mail to the owner; no `user.account.*` record exists. | One record `user.account.social_identity_linked` or `user.account.social_identity_unlinked` with `params.provider`, besides the e-mail. | The acceptance criteria of the story list the two changes among those that write a record. No PHP test asserts the absence; the codes are new, so notification-service ignores them until it knows them. |
| Passkey registration | `CompletePasskeyRegistrationCommandHandler` wrote no event, no audit entry and no notification. | The audit line `auth.passkey.registered` and the event `user.passkey_registered` (`data.userId` only), which becomes one record `user.account.passkey_registered` with `data` `{"code": "passkey_registered"}`. A failure of the outbox fails the request after the credential is stored. | A passkey is a new way to sign in to the account, so the owner must learn of it as of a password or a second-factor change (security finding SEC-06). The code is new, so notification-service ignores it until it knows it. |
| Where the record is built | `AccountNotificationEventSubscriber` queued a Messenger message in the request, after the flush. | The consumer of `user.events.v1` appends the record to the outbox, from where the relay publishes it. | The outbox replaces the Redis queue (no lost record between the save and the enqueue); the record, its id and its key are unchanged. |

## Account changes: client revocation, the audit of refusals and sign-out

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Revocation of the credentials of an OAuth client | The client stays active. | The client is disabled first and stays disabled; its credentials are revoked in batches. | A client that may still ask for tokens gets new ones while the old ones are ended, and one statement over a large client passes the time limit. |
| A refused account change | No audit line. | The audit line `auth.account.change_refused` with a fixed reason; `docs/operations.md` names the refusals that write none. | A refused change of an account is worth seeing in the audit channel. |
| One GraphQL document with `signOutUser` and then `signOutAllUser` | Both fields run. | The first ends the current session, so the second answers 401 and only that session is signed out. | The sign-out of every session needs a session that is still open. |

## SEC-06 and SEC-31: step-up of the sensitive account operations

The step-up is the one of the e-mail change and of the unlink of a provider: a session no older than the sudo-mode window (`SUDO_MODE_TTL`, 300 s) and, when the account has two-factor authentication on, a code that is checked and spent. A stale sign-in answers 403 `Re-authentication required.`, a missing code 403 `Two-factor code required.`, a wrong code 401 `Invalid two-factor code.`; a refusal before the second factor spends no code.

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| `POST /api/passkeys/register/options` and `passkeyRegistrationOptionsUser` | Any valid access token starts a registration. | Needs a recent sign-in (403 `Re-authentication required.`). The completion needs none: it redeems a challenge that only a recent sign-in could start. | A stolen access token could add a passkey of the attacker and keep the account for good (SEC-06). |
| List and removal of the passkeys | None: a passkey could be added and never taken away, and not even listed. | `GET /api/passkeys` answers `id`, `label`, `createdAt` and `lastUsedAt` (when the passkey ever signed in) of the passkeys of the caller, never the public key or the counter. `DELETE /api/passkeys/{id}` answers 204; an identifier that is not the caller's, another user's included, and an unknown one answer the same 404. The removal needs the step-up, with the code as `twoFactorCode` of the optional JSON body, and refuses (409 `LAST_SIGN_IN_METHOD`) to remove the last way to sign in of an account without a known password: a passkey, a linked provider or a known password is a way, as in the unlink of a provider, and the guard is enforced again after the removal. REST only: the mutations of the GraphQL schema stay as the PHP service had them. | The owner must be able to revoke a lost authenticator (SEC-06). |
| Passkey removal: audit line and notification | Not applicable. | The audit line `auth.passkey.removed` and the event `user.passkey_removed` (`data.userId` only), which becomes one record `user.account.passkey_removed` with `data` `{"code": "passkey_removed"}`. A failure of the outbox fails the request after the passkey is removed. The limiters are those of the existing routes: `social_unlink` for the removal and `user_collection` for the list, both keyed by the subject of the token. | As for the registration: a change of the ways to sign in is told to the owner. The code is new, so notification-service ignores it until it knows it. |
| `DELETE /api/users/{id}` and `deleteUser` | A valid access token of the owner deletes the account. | The owner needs the step-up. REST takes the code as `twoFactorCode` of an optional JSON body, as the start of a link does; GraphQL as the optional field `twoFactorCode` of `deleteUserInput`. The record of another user is still 403 and a missing one 404, before the step-up. | The deletion cannot be undone, and a stolen access token must not be enough for it (SEC-31). |
| `POST /api/2fa/setup` and `setupTwoFactorUser` | Any valid access token replaces the pending secret. | Needs a recent sign-in (403 `Re-authentication required.`). The confirmation needs none: it only completes a secret that a recent sign-in stored, and without a setup it answers `Two-factor setup not initiated.` | A stolen token must not prepare a second factor of the attacker (SEC-31). |
| E-mail change through `PATCH`/`PUT /api/users/{id}` and `updateUser` | A recent sign-in, and the code when 2FA is on. | The current password (`oldPassword`, the field of the password change) as well when the account has a password and 2FA is off; a missing or wrong one answers 400 `Old password is invalid` and spends no code. With 2FA on the code stays the proof, as before. An account without a password has the recent sign-in only. | A stolen token plus the open window of a recent sign-in changed the address, and with it the target of every password reset (SEC-31). |

## Recovery codes: new hashes use two Argon2id passes

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Parameters of a newly generated recovery-code hash | Argon2id, 19,456 KiB, four passes, one lane. | Argon2id, 19,456 KiB, two passes, one lane. | Two passes at 19 MiB is the minimum of the OWASP Password Storage Cheat Sheet; four passes only doubled the 410 ms that a batch of eight codes took. Hashes of the PHP service carry their own parameters and still verify. The eight hashes of a batch, and the stored hashes of a check, also run side by side on the blocking pool, at most one per CPU. |

## Passwords: new hashes are Argon2id, not bcrypt

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Hash of a new password | bcrypt, cost 15 in prod (about 2.3 s per hash on the reference machine, measured), 12 in test. | Argon2id PHC string, 19,456 KiB, two passes, one lane (the OWASP Password Storage Cheat Sheet setting), about 20 ms per hash and 26 ms per check. The parameters are `PASSWORD_HASH_MEMORY_KIB`, `PASSWORD_HASH_ITERATIONS` and `PASSWORD_HASH_PARALLELISM`; `PASSWORD_HASH_COST` is removed. | Every endpoint that hashes or checks a password (sign-up, sign-in, 2FA sign-in, batch, password change, reset, social and passkey sign-up) took seconds at cost 15; the OWASP setting keeps each of them far below 100 ms and costs 19 MiB per hash. |
| Hash of an existing password | bcrypt (`$2y$`), any cost. | Still verified (any `$2y$` or `$2b$` hash, any cost, and a hash of another Argon2id setting); a successful sign-in replaces it with an Argon2id hash through the existing `needs_rehash` path. | The PHP data is migrated as it is. The first sign-in of a migrated account still pays its old bcrypt cost once (about 2.3 s at cost 15); the same applies to the sign-in of an unknown address, which checks the dummy hash and now takes as long as an Argon2id check, so an unknown address answers faster than a not-yet-migrated account until that account has signed in once. |
| Concurrency of hashing | PHP-FPM workers hash one request each. | Hashing runs on the blocking pool, at most one hash per CPU at a time (a semaphore), so the memory for hashing is bounded by the number of CPUs times 19 MiB; further requests wait. The prod image sets `MALLOC_ARENA_MAX=2` and `MALLOC_MMAP_THRESHOLD_=1048576` so glibc returns the 19 MiB blocks. | A burst must queue, not spawn threads or grow the resident size. |

## Story 14.7: GraphQL depth and complexity refusals

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The message of a query over the depth or complexity limit | `Max query depth should be 20 but got 25.` and `Max query complexity should be 500 but got 520.` | `Max query depth should be 20.` and `Max query complexity should be 500.` | The GraphQL engine reports only that a limit was crossed, not by how much. The message names the limit, which is what `graphql_authentication.feature` asserts ("about depth", "about complexity"). |

## Story 14.3: rate-limit parity

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The `password_reset` limit of the scenarios | `.env.test` allows 1000 requests per address and hour, and the scenario "Password reset remains opaque after 1000 requests per email" expects `204` after 1000 requests. | The end-to-end world allows 10000, so that 1000 requests leave tokens; the service answers `429` once the bucket of the address is empty. | The PHP step evidently does not empty the bucket that the handler reads (with a limit of 1000 the next request would be a `429`); the Rust step takes its tokens from the real bucket. The limit of the world is a test setting only. |

The GraphQL arms and the REST routes of the same operation count the same limiters with the same keys; `rate_limit/coverage.rs` lists the pairs and fails when a throttled mutation is in neither the list of pairs nor the list of mutations whose REST twin has no limiter in the gate.

## Story 16.4: user operations, GraphQL operations, avatars and profile changes (parity fixes and notes)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Avatar object of a deleted account | `DeleteUserCommandHandler` deletes the object right after the user. | `DeleteUserHandler` deletes it right after the commit (a failure is logged) and the subscriber of `user.deleted` deletes it again. | The scenario "Deleting the user deletes the stored photo" asserts the object is gone when the request returns; the event alone left it until the relay ran. A repeated delete of a missing key is a no-op, so the second delete is harmless and still covers a failed first one. |
| Token of an account that no longer exists | `AccessTokenUserResolver` loads the user on every request and answers `401 Authentication required.`. | The session gate looks the account up after the session (by id for a UUID subject, by address otherwise) and answers the same 401; a failing user store answers 503. | `meUser` answered `null` for such a token, which the PHP authenticator never lets reach the resolver (the scenario "Getting the current user is rejected when the token's user no longer exists"). Deleting an account already revokes its sessions, so this guards a token whose account vanished by another way. |

## Story 16.1: contract snapshots

| Area | PHP snapshot | Rust snapshot | Why |
| --- | --- | --- | --- |
| `id` of the user in the answer of `POST /api/users/{id}/avatar` | `$ref: User-output`, whose `id` is `UuidInterface-output`, an empty `object`. | `UserOutput`, whose `id` is a `string`. | The PHP schema was a documentation defect: the service has always answered the identifier as a string (every other user operation documents it as one). `oasdiff` reports `response-property-type-changed`; it is the only breaking item left and needs the label `approved-breaking-change`. |
| Names of the components | `Error`, `ConstraintViolation`, `HealthCheck*`, `Hydra*`, `User-output`, `User.*-output`, `UuidInterface*`. | `Problem`, `ValidationProblem`, `Violation`, `DependencyFailure`, `UserOutput`, `OwnUserOutput` and one problem schema per social failure. | No operation of the PHP snapshot referenced the unused ones, and the names are no part of the wire format. The names that requests and responses referenced (`EmptyResponse.*`, `User.*`) are unchanged. |
| Request bounds the PHP snapshot never stated | None. | The schema states what the handlers enforce: no U+0000 in any string of a request (`pattern: ^[^\u0000]*$` and its variants, the `.` of the existing patterns became `[^\u0000]`), `minLength: 1` of the confirmation token, `minProperties: 1` of the passkey credential, and the fields of the token request are no longer nullable (`client_id: null` is answered 400). | The service rejects these inputs with 422 or 400 (the NUL rule is in "Text with the NUL character"); Schemathesis (`make schemathesis-validate`) reports a schema-valid request that is rejected as a failure, so the contract must not allow them. No behaviour changes. A client that validates requests against the schema sees only the tightened bounds. |
| `detail` of a problem | Required string in every problem schema. | Required string; a problem that has no text of its own is served with the reason phrase of its status (`Internal Server Error`, `Not Found`, ...), as API Platform does. | The documents match their schema, so `Schemathesis` finds no response that breaks it. No PHP test asserts a body without `detail`. |

## Story 16.3: load scenarios

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| `oauthSocialCallback` scenario | `scripts/rest-api/oauthSocialCallback.js` starts a GitHub sign-in and sends the callback with `code=load-user`. | Ported: 56 of 56 scripts. The callback runs against `provider-stub` of `docker-compose.load_test.override.yml`; the app reaches it through the new setting `OAUTH_PROVIDER_BASE_URL`, which `prod` refuses. | The callback calls the provider. The setting and the stand-in let the production image serve the scenario and the Schemathesis callback case (hooks in `tests/schemathesis/hooks.py` send a state the service issued, so the single-use state check is not weakened and 422 `invalid_state` stays). PHP had no such setting. |

## Mutation testing is no pull-request gate (2026-12-20)

| Area | Before | After | Why |
| --- | --- | --- | --- |
| Mutation testing of the changed code (NFR-2) | `make ci` ran the stage `ci-mutation` (`mutation-tests-diff`) and the pull-request workflow ran the jobs `mutation-plan`, `mutation-shard` and `mutation-tests`. | `make mutation-tests` and `make mutation-tests-diff` stay as on-demand targets and the scheduled workflow keeps the full run; `make ci` had six stages (five after the Bats change below) and the pull-request workflow has no mutation job. | Owner request of 2026-12-20: "Please remove mutation tests from the local and GitHub ci, it's too slow". |
| Makefile tests (G16) in pull-request CI and `make ci` | `make ci` ran the stage `ci-cli` (`bats`) and the pull-request workflow ran the jobs `bats-group` and `bats` (required check "Makefile tests (Bats)"), with `scripts/ci/detect-tooling-changes.sh` as the filter. | `make bats` stays as an on-demand target; `make ci` has five stages and the pull-request workflow has no Bats job. Bats is out of `required_checks` of `.claude/rust-sdlc.yml`; by the owner's decision no workflow schedules `make bats` either. | Owner request of 2026-12-20: "As part of ci optimization - remove bats ci checks from GitHub and local ci as well". |

## Hardening: transport, secrets per role, CORS anchoring (2026-12-20)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| `CORS_ALLOW_ORIGIN` matching (SEC-16) | `nelmio_cors` matches the pattern with `preg_match`, anywhere in the origin; an unanchored pattern matches a longer origin. | The service compiles `^(?:pattern)$` (case-insensitive) in every environment, so an unanchored pattern matches the whole origin only. Prod also refuses an unanchored pattern at start-up. | An allow-list that matches `https://app.example.com.evil.org` lets any site read credentialed responses. `features/cors.feature` and the unit tests keep the anchored patterns working. |
| Cleartext transports in prod (SEC-08, SEC-17) | `.env.prod` accepted any `DATABASE_URL`, `REDIS_URL`, `MAILER_DSN` and broker DSN. | `serve` and the workers refuse to start in prod with `sslmode` below `require`, `redis://`, `SMTP_ENCRYPTION=none`, a plaintext Kafka protocol or an `http://` object-store endpoint. | Credentials and personal data never cross the network in cleartext; the local stack keeps its cleartext defaults in dev and test. |
| Implicit OAuth consent in prod (SEC-14) | `OAUTH_AUTHORIZE_IMPLICIT_CONSENT` was honoured in any environment. | Prod refuses to start with it on; the test and QA stacks keep it. | A consent-less grant in production lets any client that a signed-in user visits obtain a token. |
| Credentials of the pods (SEC-12) | One environment file for every process. | Each chart role receives only the credentials its command reads, one `secretKeyRef` each; workers and the reaper hold no signing key; `DATABASE_MIGRATION_URL` is built in the migrate Job only. | A compromised worker cannot forge tokens or read the keys of other roles. |
| Gateway network (SEC-09) | `TRUSTED_PROXIES` had a default of `127.0.0.1`. | The chart refuses to render in prod and test without `config.GATEWAY_TRUSTED_CIDRS`. | A missing value made every client look like the gateway. |
| Social link of an unconfirmed account (SEC-02) | The start of a link and its callback never looked at the confirmation of the account. | `POST /api/social-identities/{provider}/link` answers 403 `account_unconfirmed` for an unconfirmed account, and the callback of a link flow redirects with the result code `account_unconfirmed` and links nothing. | A person who registered a victim's address (never confirmed) could link their own provider account and keep it after the owner confirmed. |
| Flow-binding cookie name (SEC-15) | `oauth_flow_binding`, `Path=/api/auth/social`. | `__Host-oauth_flow_binding`, `Path=/`, `Secure`, `HttpOnly`, `SameSite=Lax`, no `Domain`. | The `__Host-` prefix stops a sibling subdomain from planting the cookie. |
| Locked social sign-in | The callback answered 503 `account_locked` because the contract had no 423. | The callback answers 423 `account_locked` with a `Retry-After` of the time the lock has left (the lock time of the policy when the store cannot say). The lock of a verified provider address is checked before the account is resolved, so a locked account gets no automatic link and no new account. | A locked account no longer receives a link or an account from a social sign-in; clients see the same status for every sign-in method. |

## Sign-in timing, lockout, second factor and unconfirmed accounts (SEC-19, SEC-23, SEC-25, SEC-32)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Time of a refused sign-in (SEC-25) | A wrong password cost the check of the stored hash (bcrypt, cost 15, about 2.3 s); an unknown address cost the same. | While `PASSWORD_LEGACY_TIMING_FLOOR_MS` is above 0 (default 2500), a refused sign-in takes at least that long: an unknown address checks the Argon2id dummy and a wrong password of an account with an Argon2id hash does its own check, and each then waits out the rest of the floor with a timer after the hashing, holding no permit of the bounded queue and using no CPU. A wrong password of an account with a bcrypt hash runs its real bcrypt check and an Argon2id dummy check, with no wait. At `0` nothing waits. This supersedes the last sentence of "Hash of an existing password" above. | An unknown address answered about 26 ms, a migrated account with a bcrypt hash about 2.3 s, so the time told which addresses have an account. A second bcrypt check per refusal would let an anonymous flood of wrong passwords exhaust the hashing permits (SEC-26); a timer costs a task and no CPU. The operator sets the floor to the time of a bcrypt check at the highest cost left and to 0 once none is left. |
| Lockout key (SEC-23) | One counter and one lock per address: 20 wrong passwords from anywhere locked the account for everyone for 15 minutes, so anybody could keep a victim out. | The key is the address plus the client network (the IPv4 /24 or the IPv6 /64 of the client address; an IPv4-mapped IPv6 address counts as IPv4; a text that is no address shares the network `unknown`). 20 failures (`SIGNIN_LOCKOUT_MAX_ATTEMPTS`) lock the account for that network only. A second counter and lock per address count the failures from every network together and lock the account for everyone at `SIGNIN_LOCKOUT_ACCOUNT_MAX_ATTEMPTS` (100). A correct password from a network that is not locked signs in unless the account-wide lock stands; the answer to a lock is 423 with `Retry-After: 900` as before. | A guesser on one network can no longer lock the owner out; a distributed guesser is still bounded by the account-wide limit. |
| What a success forgets | A correct password cleared the counter and the lock. | It clears the counter of the client network only; the count of the whole account lives out its window, so a correct password does not wipe what a guesser made. A password reset clears the whole account: its counter and lock and, by a generation key (`signin_gen_<sha256>`) that the network keys carry, the counters and locks of every network. | The owner who resets a password after a lock can sign in at once (FR-39); a guesser cannot reset the account-wide count with a password of their own. |
| Passkey and social sign-in under the lock | Read `isLocked` of the address. | Read the lock of the address and of the network of the client, as the password sign-in does. | One rule for every way to sign in. |
| Wrong second-factor codes of an account (SEC-32) | Five wrong codes ended one pending step; a guesser opened a new step with the password as often as it liked. | Wrong codes are also counted per account, across pending steps, the step-up checks and the disabling of the factor (`CodeChecker`): `TWO_FACTOR_LOCKOUT_MAX_ATTEMPTS` (10) inside `TWO_FACTOR_LOCKOUT_SECONDS` (900) lock the second factor of the account for that long. While it is locked every check answers 423 with `Retry-After` (`/api/signin/2fa`, `/api/2fa/disable` and the routes of the step-up check, which answer the 423 problem document with the code `TWO_FACTOR_TOO_MANY_ATTEMPTS`) before the code is looked at, so a correct code is refused too and no time step or recovery code is spent. A correct code forgets the count. | Five attempts per step were no bound on an account whose password was known. |
| Notice of a locked second factor | None. | One record `user.account.two_factor_locked` with `data` `{"code": "two_factor_locked", "params": {"lockSeconds": 900}}`, queued once per lock to the outbox when `ACCOUNT_NOTIFICATIONS_ENABLED` is on; a queue that fails is logged and the lock stands. The code is new, so notification-service ignores it until it knows it. | The owner learns of guessing against the second factor as of the other security events of the account (story 13.2). |
| Unconfirmed accounts (SEC-19) | They stayed for ever, so a person who registered an address that was not theirs held it. | `service reap` removes an account that is still unconfirmed `UNCONFIRMED_ACCOUNT_TTL` (30 days) after its creation (`users.created_at`, new; rows that exist at the migration get the instant of the migration), through the removal of an account that `DELETE /api/users/{id}` uses: sessions and refresh tokens are revoked, every cleanup runs (passkeys, provider accounts, OAuth credentials, reset tokens, e-mail changes) and `user.deleted` goes to the outbox, so the avatar object and the caches go too. At most 10,000 accounts per run. The summary names it `unconfirmed_accounts`. | The only confirmations are the token of the confirmation mail and the completion of an e-mail change. A passkey proves nothing about the address (the sign-up with a passkey leaves the account unconfirmed, and a squatter can register their own passkey), and a provider account is never linked to an unconfirmed account, so no credential keeps an account from the reaper. An unconfirmed account that is in use (it can sign in) is removed too: the TTL is the time the owner has to confirm. An account that is confirmed between the read and the removal is still removed; the window is one transaction. The cache entries of a removed account are display-only and expire by their time to live. |
| `POST /api/2fa/recovery-codes` with a body | A body of any content was ignored. | By owner decision of 2026-12-20, the operation takes no body, like the setup: none or `{}` is accepted, any other content is a 400 `This operation does not accept request body content.`, and the snapshot declares the body optional with a 400 response. | The snapshot declared a required body that the service never read, so Schemathesis reported a schema-violating request (a missing body) as accepted once the operation became reachable. |

## createUserBatch offered rate lowered to single-pod Argon2id capacity, by owner decision of 2026-12-20

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The load profile of `POST /api/users/batch` (`tests/Load/config.json.dist`) | The profiles of the PHP template offered 10, 50, 100 and 200 batches per second (smoke, average, stress, spike), hashed with bcrypt in PHP-FPM. | 10, 5, 8 and 12 batches per second, with virtual users at twice the rate except for `smoke`. | The Argon2id OWASP minimum costs about 20 to 25 ms of CPU per hash, and one 4-vCPU pod sustains about 10 to 11 batches of ten per second. The old rates made `stress` and `spike` reach the 10 s request budget. The owner chose to size the profile to one pod, and not to lower the hashing cost; the measurements and the rule are in `docs/load-testing.md`. |

## Outbox relay: leased claim (owner decision of 2026-12-20)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Outbox relay (FR-11) | Leased-claim outbox relay, by owner decision of 2026-12-20. The PHP relay (a Messenger worker over the transport) held no database lock while it sent. | `service outbox-relay` claims rows with one short `UPDATE` (`claim_token`, `claimed_until = now() + OUTBOX_LEASE_MS`, `FOR UPDATE SKIP LOCKED`), publishes with no transaction and no pooled connection, and marks only the rows that still carry its token (`docs/adr/0013-leased-claim-outbox-relay.md`). A row is claimable only when no earlier row of its key is unpublished. | The first Rust relay kept a `FOR UPDATE` transaction open across the Kafka publish: a broker stall pinned the `xmin` horizon of the database (no vacuum on any table) and held a pooled connection. Delivery stays at least once and every consumer deduplicates on `(event_id, event_type)`. |
| Lease length | None. | `OUTBOX_LEASE_MS` (default 30000); it must exceed `KAFKA_DELIVERY_TIMEOUT_MS` and `0` is rejected at start-up. A row whose relay stalled past the lease is claimed by another relay, which may publish it a second time; the first relay's mark is refused and counted as `reason="lease_lost"`. | A lease that is shorter than a publish would let two relays hold one row. |

## Profile update: wrong current password and password-change step-up (owner decision of 2026-12-20)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Wrong `oldPassword` on `PUT`/`PATCH /api/users/{id}` and `updateUser` (UR-SEC-20) | PHP did not count a wrong oldPassword or require step-up; owner approved 2026-12-20. | A wrong or missing current password counts as a failed attempt in the per-account lockout store of the sign-in, with the same threshold, window and client-network scope. While the account is locked the update answers 423 with the sign-in's problem document and `Retry-After`, before the password is looked at; the failure that reaches the limit writes the same `lockout` audit line and counts `user_service_account_lockouts_total`. A correct current password forgets the failures of the client network, as a successful sign-in does. An unreachable lockout store answers 503 with `Retry-After`. | The current password of the profile update was a free guessing oracle for a stolen access token. |
| Step-up for a password change | A password change needed only the current password. | A request that changes the password needs a sign-in within the step-up window (403 `REAUTHENTICATION_REQUIRED`) and, on an account with 2FA on, a valid second-factor code (403 when missing, 401 when wrong, 423 when locked), as the other sensitive changes do. | A stolen access token alone could change the password. |

## Unconfirmed accounts hold no second factor or passkey, and the batch needs a scope (owner approved 2026-12-20)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Two-factor setup on an unconfirmed account (SEC-02) | `POST /api/2fa/setup` and the GraphQL mutation never looked at the confirmation of the account. | Both answer 403 `account_unconfirmed` ("Confirm your e-mail address before you set up two-factor authentication.") before any state change; the code is the one of the social link. | A second factor belongs to an address whose owner has proved it. |
| Passkey registration on an unconfirmed account (SEC-02) | `POST /api/passkeys/register/options`, `/register/complete` and the GraphQL equivalents never looked at the confirmation. | Both steps answer 403 `account_unconfirmed` ("Confirm your e-mail address before you register a passkey."); the second step leaves its challenge unclaimed. A passkey sign-up still creates an unconfirmed account and sends the confirmation mail, so its owner adds a second passkey after the confirmation. | A passkey belongs to an address whose owner has proved it. |
| Password reset of an unconfirmed account (SEC-02) | The confirmation of a reset removed the passkeys, the provider links and the OAuth credentials of the account and left its second factor. | The hook `UnconfirmedTwoFactorReset` also clears the secret, the time step and the recovery codes of an account that was never confirmed, in the transaction of the reset. A confirmed account keeps its second factor. | A second factor that was stored before the rule must not outlive the first reset. |
| Scope of the batch registration | `POST /api/users/batch` needed the role `ROLE_SERVICE`. | It needs the role and the scope `users:create` in the `client_credentials` access token (`scope=users:create` at `POST /api/oauth/token`; a client with an empty list of scopes may have it, a client with a list needs it listed). A service token without it gets 403 with the problem document and `WWW-Authenticate: Bearer error="insufficient_scope", scope="users:create"` (RFC 6750 section 3.1). The token without a `scope` parameter still carries `email` only. | The role says who the caller is; the scope says what this token was granted, so a service token minted for another purpose cannot register accounts. |

## Request limits and stricter refusals (2026-12-25, owner approval)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Client authentication at the token endpoint (H-3) | The body won over the `Basic` header for each credential. | Credentials both as `Basic` and as `client_secret` in the body are `400 invalid_request`, as is a body `client_id` that differs from the `Basic` one. | RFC 6749 §2.3 allows one method per request. |
| Mutations per GraphQL document (H-10) | Bounded by the query complexity only. | At most `GRAPHQL_MAX_ROOT_MUTATIONS` (10) root mutation fields, aliases and fragment spreads counted; else `TOO_MANY_MUTATIONS` and nothing runs. | One request must not stand for any number of changes. |
| A root mutation that shares its response name with another root field (`__typename` included) | Merged into one field, or refused by the validation. | The error `REPEATED_MUTATION` (`extensions.status` 400), and nothing runs. | The GraphQL library runs both fields, while the rate limiters count one call for each response name. |
| Large GraphQL document | Bounded by the query complexity and depth only. | At most 5,000 parts and 100,000 argument values, fragments and variables written out, 8 arguments on a field or directive, 64 levels and 128 characters in a name, and every block string closed; else the error `DOCUMENT_TOO_LARGE` (`extensions.status` 400), and nothing runs. | A document is measured before the library reads it. |
| URL parameters of a GraphQL `POST` with a JSON body | Fill in the members that the body leaves out. | Ignored, by the handler and by the rate limiters. | Both must read the same operation. |
| Open connections (H-11) | Bounded by the workers of the PHP server. | The API listener holds at most `HTTP_MAX_CONNECTIONS` (768) connections; further clients wait in the accept backlog. Start-up and liveness probes read `/healthz` on the management port. | Connections cost memory, and a restart would not free a flooded pod. |
| Password checks of one client (H-15) | Bounded by the workers of the PHP server. | At most `PASSWORD_HASH_MAX_PER_CLIENT` (10) requests of one client address at once, else `503` with `Retry-After`. A registration, a batch or a reset confirmation that the hasher refuses as busy is `503`, not `500`. | One address must not fill the queue of the hashes, and a refused hash is a temporary state. |

## Readiness does not ask the message broker (owner decision of 2026-12-26)

| Area | PHP and plan (FR-16) | Rust | Why |
| --- | --- | --- | --- |
| `GET /api/health` and the message broker | The queue service is part of readiness: a broker that is down answers 500 (`features/health_check.feature`, "Checking the health when the queue service is unavailable"). | 204 while the database, the cache and the key files are fine, whatever Kafka does. The outbox relay beats its heartbeat only once the brokers have answered it, so a release with wrong Kafka settings still fails (`docs/adr/0006-health-and-liveness.md`). | Requests only write to the outbox, so an outage of Kafka delays events and must not take the API out of rotation. |

## Consent at sign-up and daily limits of the sign-up mails (issue 573, 2026-12-29)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Consent of a sign-up | Not recorded; only the form of the website checked its box. | `createUser` takes the optional `acceptedPrivacyVersion` (REST and GraphQL). A version of `PRIVACY_POLICY_VERSIONS` is stored with the time of the service, another one is `422` `PRIVACY_VERSION_UNKNOWN`. A client that sends nothing works as before. | The operator has to show which text a person accepted and when. |
| Sign-up mails of all clients | No daily limit. | `SIGNUP_MAIL_DAILY_LIMIT` (200) a day in UTC, else `429` `SIGNUP_DAILY_LIMIT_REACHED`. | The mail plan sends 300 mails a day for everything; password resets need some of them. |
| Sign-up mails to one address | A wait between resends only; a deletion of the account ends it. | `SIGNUP_MAIL_RECIPIENT_DAILY_LIMIT` (5) a day in UTC, else `429` `SIGNUP_RECIPIENT_LIMIT_REACHED`. | Nobody can fill the mailbox of somebody else. |
| Mails of a requested address change | No daily limit. | Three count for the limit for all clients, the notice of the completed change in advance; the mail to the new address counts for one address, too. | One account could use up the mails of the day in ten minutes. |
| Sign-up mails of one client | Limits per minute only, which allow thousands a day. | `SIGNUP_MAIL_IP_RATE_LIMIT_*` (20 a day; an address change counts too), else `429` `SIGNUP_CLIENT_LIMIT_REACHED`. | One address could use up the mails of the day in about an hour. |
| Address changes of one account | A limit per minute only. | `EMAIL_CHANGE_USER_RATE_LIMIT_*` (3 a day), else `429` `EMAIL_CHANGE_LIMIT_REACHED`. | One account could use up the mails of the day in ten minutes. |
| Problem documents | No `code` member. | The `429` documents of these limits carry `code`. | The website has to tell them from the limits per minute. |
