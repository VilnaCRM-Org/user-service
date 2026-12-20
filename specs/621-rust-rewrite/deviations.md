# Documented deviations from the PHP service

A deviation is a place where the Rust service is deliberately stricter than the PHP one and no PHP Behat or
PHPUnit test asserts the PHP behaviour. Where a PHP test asserts it, the Rust service matches PHP and is not listed.

## Two-factor confirmation spends the time step of its code (RFC 6238 section 5.2)

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The code of `POST /api/2fa/confirm` and its time step | `verifyTotpForSetupOrFail` checks the code and leaves its step unspent "to the first sign-in", so the same six digits sign in once more while the step is in the window. | The step that the code matched becomes `last_accepted_totp_timestep` of the account, in the transaction that turns 2FA on (`TwoFactorEnrollment::enable`, under the row lock). The same code at sign-in, step-up or disable answers 401 `Invalid two-factor code.`; the code of the next step is accepted once. | RFC 6238 section 5.2 and the OWASP guidance forbid accepting a code twice. The value is set, not raised to the maximum of the old and new value: the old value belongs to a secret that is gone, and a stale pending sign-in that completed after a disable could leave it ahead of the new secret, so that the first sign-in with the confirmed secret failed for up to one step. The two PHP scenarios that confirm and sign in at once ("Complete 2FA enable and subsequent sign-in lifecycle", "2FA enable revokes other sessions then new sign-in requires 2FA") keep their wording; the step that produces the second-factor code after a confirm uses the code of the next time step, which the window accepts. |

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

The mails of an e-mail change are rendered in the default locale (`en`), as in PHP, where the event subscriber runs in
the worker without a request.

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

## Story 13.2: account notifications

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| Social link and unlink | `SocialIdentityLinkedNotificationSubscriber` and its unlink twin send an e-mail to the owner; no `user.account.*` record exists. | One record `user.account.social_identity_linked` or `user.account.social_identity_unlinked` with `params.provider`, besides the e-mail. | The acceptance criteria of the story list the two changes among those that write a record. No PHP test asserts the absence; the codes are new, so notification-service ignores them until it knows them. |
| Passkey registration | `CompletePasskeyRegistrationCommandHandler` wrote no event, no audit entry and no notification. | The audit line `auth.passkey.registered` and the event `user.passkey_registered` (`data.userId` only), which becomes one record `user.account.passkey_registered` with `data` `{"code": "passkey_registered"}`. A failure of the outbox fails the request after the credential is stored. | A passkey is a new way to sign in to the account, so the owner must learn of it as of a password or a second-factor change (security finding SEC-06). The code is new, so notification-service ignores it until it knows it. |
| Where the record is built | `AccountNotificationEventSubscriber` queued a Messenger message in the request, after the flush. | The consumer of `user.events.v1` appends the record to the outbox, from where the relay publishes it. | The outbox replaces the Redis queue (no lost record between the save and the enqueue); the record, its id and its key are unchanged. |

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

## createUserBatch offered rate lowered to single-pod Argon2id capacity, by owner decision of 2026-12-20

| Area | PHP | Rust | Why |
| --- | --- | --- | --- |
| The load profile of `POST /api/users/batch` (`tests/Load/config.json.dist`) | The profiles of the PHP template offered 10, 50, 100 and 200 batches per second (smoke, average, stress, spike), hashed with bcrypt in PHP-FPM. | 10, 5, 8 and 12 batches per second, with virtual users at twice the rate except for `smoke`. | The Argon2id OWASP minimum costs about 20 to 25 ms of CPU per hash, and one 4-vCPU pod sustains about 10 to 11 batches of ten per second. The old rates made `stress` and `spike` reach the 10 s request budget. The owner chose to size the profile to one pod, and not to lower the hashing cost; the measurements and the rule are in `docs/load-testing.md`. |
