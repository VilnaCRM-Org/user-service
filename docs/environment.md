# Environment variables

This is the reference of every variable the template reads: the service settings, the compose and Make variables, and the two test seeds. Each row names the default, the consumer and the name the PHP service template used (empty when there was none). The document-drift check (`make docs-check`, rule 5) keeps this file equal to the sources: the help of `service serve`, `service migrate` and `service healthcheck`, the variables of the four compose files, the names in `.env` and `.env.test`, the variables the `Makefile` and its fragments declare with `?=`, and the keys of `[env]` in `.cargo/config.toml`.

A service that adds variables for its own adapters adds their rows here. The sync never overwrites this file.

## Service settings

"Required" means the command fails with exit status 2 when the variable is missing. Durations use the `humantime` syntax (`500ms`, `2s`, `1m`).

| Name | Type | Default | Required | Consumer | PHP name |
| --- | --- | --- | --- | --- | --- |
| `APP_ENV` | `dev`, `test` or `prod` | `prod` | no | `service`, `service migrate` (the GraphQL explorer is on in `dev` only; `prod` refuses an unencrypted database connection, `migrate` included); compose | `APP_ENV` |
| `APP_HOST` | IP address | `0.0.0.0` | no | `service serve`; `service healthcheck` (probes this address, or the loopback address when this one is `0.0.0.0` or `::`); the management listener of `service outbox-relay`, `service consume` and `service mail-relay` | none (Caddy) |
| `APP_PORT` | integer 0 to 65535 (0 = any free port, for tests) | `8081` | no | `service serve`, `service healthcheck`; compose | listener `:8081` in the Caddyfile |
| `APP_MANAGEMENT_PORT` | integer 0 to 65535 (0 = any free port, for tests) | `9090` | no | `service serve`, `service outbox-relay`, `service consume`, `service mail-relay` (the management listener that serves the Prometheus metrics, never reachable through the gateway routes; the chart sets it per container, because the containers of a pod share one network namespace: 9090 for the web pod, `outbox-relay` and `consume`, 9091 for `mail-relay`, which runs in the pod of `outbox-relay`; the ServiceMonitor of the chart scrapes the workers through a headless Service each) | none |
| `LOG_LEVEL` | `tracing` filter directives | `info` | no | `service serve` (the other commands write plain text) | none |
| `DATABASE_URL` | `postgres://` or `postgresql://` URL | none | yes for `serve`, `migrate`, `migrate revert`, `check-config` | `service`; `sqlx-cli`; `#[sqlx::test]`; the end-to-end world | `DB_URL` |
| `DATABASE_MIGRATION_URL` | `postgres://` or `postgresql://` URL | `DATABASE_URL` | no | `service migrate`, `service migrate revert` (`docker-compose.prod.yml` requires it, a direct connection: a host named `pooler` or `pgbouncer`, or `DATABASE_POOLED=true`, is refused; a development password is refused in `prod`; with `APP_ENV=prod` the URL needs `sslmode=require`, `verify-ca` or `verify-full`, as it does for `serve`) | none |
| `DATABASE_MAX_CONNECTIONS` | integer 1 to 100 | `10` | no | `service`; the Helm chart sets it per role (web 8, outbox relay 3, mail relay 10, events 4, reap 2, migrate 1; see [PostgreSQL](operations.md#connection-budget)) | none |
| `DATABASE_MIN_CONNECTIONS` | integer 0 to 100, not above `DATABASE_MAX_CONNECTIONS` | `0` | no | `service` (connections the pool keeps open while idle; 0 opens them on demand) | none |
| `DATABASE_TEST_BEFORE_ACQUIRE` | `true` or `false` | `true` | no | `service` (the pool pings an idle connection before it hands it out; `false` saves one round trip per acquisition and leaves a connection that the pooler or the server closed to fail its first statement) | none |
| `DATABASE_POOLED` | `true` or `false` | not set or empty (the service guesses from `DATABASE_URL`) | no | `service`, `service migrate` (whether the connection goes through the PgBouncer pooler; it overrides the guess from the host name, a label that contains `pooler` or `pgbouncer`, and from the port 6432. Set it to `true` for a pooled URL and to `false` for a direct one, `migrate` included: `migrate` refuses `true`. In `prod` a statement cache of `0` is refused unless `DATABASE_POOLED=false` is set. `service check-config` prints the effective value and whether it was declared or guessed) | none |
| `DATABASE_STATEMENT_CACHE_CAPACITY` | integer 0 to 1000 | `100` | no | `service` (prepared statements each connection keeps; `0` turns the cache off and is accepted only for a direct database URL, because behind PgBouncer in transaction mode the unnamed statements fail with 08P01 and 26000 and `service` refuses the value at startup and in `service check-config`; a value above 0 needs PgBouncer 1.21 or later with `max_prepared_statements` at least as high, see [The database pool and the pooler](operations.md#the-database-pool-and-the-pooler)) | none |
| `DATABASE_LOCK_TIMEOUT` | duration, `1ms` to `24d` | `5s` | no | `service`, including `service migrate` (sent to PostgreSQL as `lock_timeout`; a statement that waits longer for a lock is cancelled; raise it for a migration that has to wait for a busy table) | none |
| `DATABASE_IDLE_IN_TRANSACTION_TIMEOUT` | duration, `1ms` to `24d` | `30s` | no | `service` (sent as `idle_in_transaction_session_timeout`; a session that holds a transaction open and sends nothing for this long is ended) | none |
| `DATABASE_IDLE_TIMEOUT` | duration, `1s` to `24h` | `5m` | no | `service` (an idle pool connection is closed after it) | none |
| `DATABASE_MAX_LIFETIME` | duration, `1s` to `24h` | `30m` | no | `service` (the pool replaces a connection after it) | none |
| `DATABASE_ACQUIRE_TIMEOUT` | duration | `2s` | no | `service` | none |
| `DATABASE_STATEMENT_TIMEOUT` | duration, `1ms` to `24d` (`0`, a value below `1ms` and a value above `24d` are rejected) | `5s` | no | `service`, including `service migrate` (see [Migrations and rollback](operations.md#migrations-and-rollback)) | none |
| `DATABASE_WAIT_TIMEOUT` | duration | `30s` | no | `service migrate` (one attempt per second until it elapses) | entrypoint loop, 60 tries |
| `HEALTH_PROBE_TIMEOUT` | duration | `3s` | no | `service` | none |
| `HTTP_REQUEST_TIMEOUT` | duration | `10s` | no | `service` | none |
| `HTTP_HEADER_READ_TIMEOUT` | duration | `10s` | no | `service serve` (a connection that has not sent a complete request head within it is closed, which ends slow-header clients) | none |
| `HTTP_MAX_BODY_BYTES` | integer 1 024 to 10 485 760 | `65536` | no | `service` | none |
| `SHUTDOWN_GRACE_PERIOD` | duration | `10s` | no | `service` | none |

Cross-field rules checked at start-up: `HEALTH_PROBE_TIMEOUT >= DATABASE_ACQUIRE_TIMEOUT`; `HEALTH_PROBE_TIMEOUT > VALKEY_CONNECT_TIMEOUT + 2 * VALKEY_COMMAND_TIMEOUT`; `HTTP_REQUEST_TIMEOUT > HEALTH_PROBE_TIMEOUT`; `OUTBOX_LEASE_MS > KAFKA_DELIVERY_TIMEOUT_MS` (a publish that the delivery timeout still allows must end before the lease on its rows does; `service serve`, `service check-config` and every worker apply it); `JWT_PUBLIC_KEY_FILE` must be the public half of `JWT_PRIVATE_KEY_FILE` when both can be read. In `prod`, `APP_SECRET`, `OAUTH_ENCRYPTION_KEY`, `TWO_FACTOR_ENCRYPTION_KEY` and `MAIL_PAYLOAD_ENCRYPTION_KEY` must be set to a non-development value; `APP_SECRET`, `OAUTH_ENCRYPTION_KEY` and `MAIL_PAYLOAD_ENCRYPTION_KEY` need at least 32 bytes (white space around the value does not count; credentials issued elsewhere, such as SMTP, database, social-provider and object-storage secrets, have no length rule) and `TWO_FACTOR_ENCRYPTION_KEY` must be base64 of exactly 32 bytes; none of the four key files (`JWT_*_KEY_FILE`, `OAUTH_*_KEY_FILE`) may be one of the key pairs committed under `tests/support/fixtures/jwt/` (compared by the SHA-256 of the PEM); `CORS_ALLOW_ORIGIN` must be anchored (`^...$`, without a top-level `|`) unless it is the default that matches nothing; the workers (`outbox-relay`, `mail-relay`, `consume`, `reap`, `redrive`, `replay-outbox`) read `APP_ENV` too (default `prod`) and apply the same rules to the secrets they hold (`DATABASE_URL`, `KAFKA_SASL_PASSWORD`, `AVATAR_S3_SECRET_ACCESS_KEY`, `SMTP_PASSWORD`, `MAIL_PAYLOAD_ENCRYPTION_KEY`), so must the secret of every integration that is switched on (`SMTP_PASSWORD` with `SMTP_USERNAME`, `KAFKA_SASL_PASSWORD` with `KAFKA_SASL_MECHANISM`, `AVATAR_S3_SECRET_ACCESS_KEY` with `AVATAR_S3_ACCESS_KEY_ID` and the client secret of each social provider with its client id), the password of `DATABASE_URL` must not be a development value and `FRONTEND_BASE_URL` must be an `https` origin without a path. `OAUTH_PROVIDER_BASE_URL` must be empty in `prod`. With `AVATAR_STORAGE_DRIVER=s3` (the default), `AVATAR_S3_ENDPOINT` must be set in `prod`, so that the object store never falls back to the AWS regional endpoint. In `dev` and `test` an empty `FRONTEND_BASE_URL` falls back to `http://localhost:3000`. Production also refuses every cleartext connection (SEC-08, SEC-17): `DATABASE_URL` must set `sslmode=require`, `verify-ca` or `verify-full` (the mode is read as the connection reads it, so `PGSSLMODE` counts when the URL has none); `VALKEY_URL` and `VALKEY_LOCKOUT_URL` must be `rediss://` or `rediss+sentinel://`; `SMTP_ENCRYPTION` must be `starttls` or `tls`, never `none`; `KAFKA_SECURITY_PROTOCOL` must be `ssl` or `sasl_ssl`, and with `sasl_ssl` the mechanism (`KAFKA_SASL_MECHANISM`), the user (`KAFKA_SASL_USERNAME`) and the password (`KAFKA_SASL_PASSWORD`) must be set; with the s3 driver `AVATAR_S3_ENDPOINT` must be an `https://` URL (the local driver reaches no endpoint). The workers (`outbox-relay`, `consume`, `reap`, `redrive`, `replay-outbox`: database, Kafka and object store; `mail-relay`: database and SMTP) apply the rules of the transports they use. There is no switch that turns a rule off: `dev` and `test` keep the cleartext defaults of the local stack. `OAUTH_AUTHORIZE_IMPLICIT_CONSENT` must be off in `prod` (SEC-14): with it on, the authorization endpoint grants every request of a signed-in user without a consent screen, which only the test and QA stacks (`.env.test`, the QA compose file) do on purpose. `CORS_ALLOW_ORIGIN` is matched against the whole origin in every environment (the service wraps it as `^(?:pattern)$`, case-insensitively), so an unanchored pattern cannot match a longer origin. The Helm chart refuses to render with `appEnv` `prod` or `test` unless `config.GATEWAY_TRUSTED_CIDRS` names the network of the gateway pods (SEC-09). A configuration problem names its variable and never prints the value of one.

## Application settings

Every variable below is optional: an unset or blank value takes the default of the table. The exceptions are the secrets and `FRONTEND_BASE_URL`, which production refuses to leave empty (see the rules above). Each has a flag of the same name in lower case with hyphens (`--valkey-url`) on `service serve` and `service check-config`. Durations in seconds are plain integers; `*_TTL` variables of the tokens group use ISO 8601 (`PT1H`, `P1M`). The names are those of the PHP service where one existed; the new ones (`VALKEY_*`, `SMTP_*`, `KAFKA_*`, `FEATURE_FLAGS_*`, `GATEWAY_*`, the `*_KEY_FILE` paths) replace its Symfony, AWS and Mercure configuration. The limiters keep the names, defaults and intervals of the PHP `.env`.

| Name | Default | Description |
| --- | --- | --- |
| `APP_SECRET` | empty | Application secret; a non-development value is required in prod |
| `API_BASE_URL` | `https://localhost` | Public base URL of this service, which the social sign-in callbacks are built on |
| `FRONTEND_BASE_URL` | empty | Origin of the frontend, which every link in a mail is built on ([language of a link](operations.md#the-language-of-the-mails)); an https origin without a path, required in prod (dev and test fall back to `http://localhost:3000`) |
| `CORS_ALLOW_ORIGIN` | `(?!)` | Regular expression of the origins that CORS allows; the default matches nothing |
| `COMMIT_SHA` | empty | Commit that the image was built from, which /version.json answers; the build sets it |
| `PRIVACY_POLICY_VERSIONS` | empty | Versions of the privacy text that a sign-up may accept (`acceptedPrivacyVersion`), separated by commas: up to 64 letters, digits, dots, underscores or hyphens each. A sign-up that names another version is refused, so the default refuses every version, and a sign-up that names none is always taken. Keep an old version in the list as long as a client may still send it ([operations.md](operations.md#sign-up-consent-and-the-daily-mail-limits)) |
| `VALKEY_URL` | `redis://valkey:6379/0` | redis:// or rediss:// URL of Valkey, or redis+sentinel:// or rediss+sentinel:// with the name of the primary as the path (PHP REDIS_URL) |
| `VALKEY_LOCKOUT_URL` | empty | URL, as VALKEY_URL, of the Valkey that holds the sign-in lockout counters; VALKEY_URL when empty (PHP REDIS_LOCKOUT_URL) |
| `VALKEY_SSL_CA_FILE` | empty | PEM file of the certificate authority of Valkey and its Sentinels, trusted in place of the public ones; the public ones when empty |
| `VALKEY_CONNECT_TIMEOUT` | `500ms` | Timeout of opening a Valkey connection |
| `VALKEY_COMMAND_TIMEOUT` | `250ms` | Timeout of one Valkey command |
| `USER_CACHE_TTL_SECONDS` | `600` | Seconds a user stays in the read cache by id |
| `USER_EMAIL_CACHE_TTL_SECONDS` | `300` | Seconds a user stays in the read cache by e-mail |
| `JWT_ISSUER` | `vilnacrm-user-service` | Issuer claim of every access token |
| `JWT_AUDIENCE` | `vilnacrm-api` | Audience claim of every access token |
| `JWT_TOKEN_TTL` | `3600` | Seconds a JWT stays valid |
| `AUTH_ACCESS_TOKEN_TTL_SECONDS` | `900` | Seconds an access token of a session stays valid |
| `AUTH_STANDARD_SESSION_TTL_SECONDS` | `900` | Seconds a session without remember-me lasts |
| `AUTH_REMEMBER_ME_SESSION_TTL_SECONDS` | `2592000` | Seconds a remember-me session lasts |
| `AUTH_STANDARD_COOKIE_MAX_AGE` | `900` | Max-Age of the cookie of a session without remember-me |
| `AUTH_REMEMBER_ME_COOKIE_MAX_AGE` | `2592000` | Max-Age of the cookie of a remember-me session |
| `SIGNIN_LOCKOUT_MAX_ATTEMPTS` | `20` | Failed sign-ins of one account from one client network (the IPv4 /24 or the IPv6 /64 of the client address) inside the window that lock the account for that network. A guesser on another network cannot lock the owner out |
| `SIGNIN_LOCKOUT_ACCOUNT_MAX_ATTEMPTS` | `100` | Failed sign-ins of one account from every client network together, inside the window, that lock the account for everyone (1 to 1000000); it bounds a distributed guesser. A correct password from a network that is not locked signs in unless this lock stands |
| `SIGNIN_LOCKOUT_SECONDS` | `900` | Seconds a locked account stays locked |
| `SIGNIN_LOCKOUT_ATTEMPT_WINDOW_SECONDS` | `3600` | Seconds a failed sign-in counts towards the lockout |
| `PASSWORD_HASH_MEMORY_KIB` | `19456` | Argon2id memory cost in KiB of every new password hash, 8 to 1048576 (OWASP Password Storage Cheat Sheet: 19 MiB with 2 passes). The service computes at most one hash per CPU at a time, so its memory for hashing is bounded by that many times this value. A hash of other parameters, and every bcrypt hash of the PHP service, is replaced at the next successful sign-in. `.env.test` sets `8` to keep the tests fast |
| `PASSWORD_HASH_ITERATIONS` | `2` | Argon2id passes of every new password hash, 1 to 16 |
| `PASSWORD_HASH_PARALLELISM` | `1` | Argon2id lanes of every new password hash, 1 to 16 |
| `PASSWORD_LEGACY_TIMING_FLOOR_MS` | `2500` | Milliseconds, 0 to 10000, that a refused sign-in takes at least, so that an address without an account (or an account with an Argon2id hash) takes as long as an account that still has a bcrypt hash of the PHP service (cost 15 there, about 2.3 s). The service waits out the rest after its Argon2id check with a timer, outside the hashing queue: no permit and no CPU. A wrong password of an account with a bcrypt hash does its own bcrypt check and is not padded. Set it to the time of a bcrypt check at the highest cost left, and to `0` once no bcrypt hash is left |
| `PASSWORD_HASH_MAX_WAITERS` | `0` | Password checks that may wait for a free CPU, 0 to 1000000; `0` means 64 times the CPUs (about 1.7 s of waiting at the default cost). The next check is refused at once, and a sign-in answers `503` with `Retry-After: 1`; a new hash for an account write (registration, a batch, a password change) uses at most half the CPUs, so a batch cannot starve sign-in, and waits in its own queue of at least 256 (never shorter than the value above); a recovery-code check of sign-in is bounded by the same queue as a password check, and past it is refused at once with the same busy failure |
| `PASSWORD_HASH_MAX_PER_CLIENT` | `10` | Requests of one client address (an IPv6 `/64`) that may hash or check a password or a recovery code at once on one pod, 1 to 1000000. A place is held while the hashes of a request are computed, and the hashes of one request that run at once share it. The next one is refused like a full queue: `503` with `Retry-After: 1` over REST, the unavailable error over GraphQL. The cap applies to a request when it begins hashing: one that was admitted finishes its later hashes, even if that goes over the cap for a moment. A passkey sign-up or a social sign-in that is refused this way has used its challenge or state, so the client starts over. A peer outside `GATEWAY_TRUSTED_CIDRS` counts under its own address; requests of the gateway itself use the global queue of `PASSWORD_HASH_MAX_WAITERS` |
| `TWO_FACTOR_LOCKOUT_MAX_ATTEMPTS` | `10` | Wrong second-factor codes of one account, counted across its pending sign-ins, the step-up checks and the disabling of the factor, that lock its second factor (1 to 1000000). A correct code forgets the count |
| `TWO_FACTOR_LOCKOUT_SECONDS` | `900` | Seconds a wrong second-factor code counts from the first one, and seconds the second factor of the account stays locked: every check answers `423` with `Retry-After`, and the owner gets the notification `user.account.two_factor_locked` |
| `JWT_PRIVATE_KEY_FILE` | `/run/secrets/jwt/private.pem` | Path of the mounted PEM private key that signs the access tokens |
| `JWT_PUBLIC_KEY_FILE` | `/run/secrets/jwt/public.pem` | Path of the mounted PEM public key that verifies the access tokens |
| `OAUTH_PRIVATE_KEY_FILE` | `/run/secrets/oauth/private.pem` | Path of the mounted PEM private key of the OAuth authorization server (PHP OAUTH_PRIVATE_KEY) |
| `OAUTH_PUBLIC_KEY_FILE` | `/run/secrets/oauth/public.pem` | Path of the mounted PEM public key of the OAuth authorization server (PHP OAUTH_PUBLIC_KEY) |
| `OAUTH_PASSPHRASE` | empty | Passphrase of the OAuth private key; empty when the key has none |
| `OAUTH_ENCRYPTION_KEY` | empty | Key that encrypts authorization codes and refresh tokens; a non-development value is required in prod |
| `OAUTH_AUTHORIZE_IMPLICIT_CONSENT` | `0` | Whether the authorization endpoint grants every request of a signed-in user without a consent screen; off refuses them all |
| `OAUTH_ENABLE_IMPLICIT_GRANT` | `0` | Ignored: the server has no implicit grant; `serve` warns when it is switched on |
| `OAUTH_PERSIST_ACCESS_TOKEN` | `1` | Whether issued access tokens are stored. Keep it on: a service token whose record is not stored is refused (401), as a revoked one is |
| `TWO_FACTOR_ENCRYPTION_KEY` | empty | Key that encrypts the two-factor secrets: 32 bytes in base64. A non-development value is required in prod, where a key of another shape stops the start; elsewhere an unusable key leaves the service running and the two-factor setup answering 500 |
| `ACCEPTED_KEY_CHANGES` | empty | Names of the keys that a planned rotation may change, separated by commas: `jwt`, `oauth`, `oauth-encryption`, `two-factor-encryption`. `service serve` stops when another key is not the one that the database was used with (`docs/secrets.md`, Key change detection) |
| `ACCESS_TOKEN_TTL` | `PT1H` | ISO 8601 lifetime of an OAuth access token |
| `AUTH_CODE_TTL` | `PT10M` | ISO 8601 lifetime of an authorization code |
| `REFRESH_TOKEN_TTL` | `P1M` | ISO 8601 lifetime of a refresh token |
| `REFRESH_TOKEN_GRACE_WINDOW_SECONDS` | `60` | Seconds in which a rotated refresh token is still accepted |
| `PENDING_2FA_TTL_SECONDS` | `300` | Seconds a sign-in waits for its second factor |
| `CONFIRMATION_TOKEN_LENGTH` | `32` | Length of an e-mail confirmation token, at least 32 |
| `PASSWORD_RESET_TOKEN_LENGTH` | `32` | Length of a password-reset token, at least 32 |
| `PASSWORD_RESET_TOKEN_EXPIRATION_HOURS` | `1` | Hours a password-reset token stays valid |
| `OAUTH_STATE_TTL_SECONDS` | `600` | Seconds the state of a social sign-in flow stays valid |
| `OAUTH_GITHUB_CLIENT_ID` | empty | Client id of the Github OAuth application; the provider is off when empty |
| `OAUTH_GITHUB_CLIENT_SECRET` | empty | Client secret of the Github OAuth application |
| `OAUTH_GITHUB_REDIRECT_URI` | empty | Redirect URI registered with Github; API_BASE_URL/api/auth/social/github/callback when empty |
| `OAUTH_GOOGLE_CLIENT_ID` | empty | Client id of the Google OAuth application; the provider is off when empty |
| `OAUTH_GOOGLE_CLIENT_SECRET` | empty | Client secret of the Google OAuth application |
| `OAUTH_GOOGLE_REDIRECT_URI` | empty | Redirect URI registered with Google; API_BASE_URL/api/auth/social/google/callback when empty |
| `OAUTH_FACEBOOK_CLIENT_ID` | empty | Client id of the Facebook OAuth application; the provider is off when empty |
| `OAUTH_FACEBOOK_CLIENT_SECRET` | empty | Client secret of the Facebook OAuth application |
| `OAUTH_FACEBOOK_REDIRECT_URI` | empty | Redirect URI registered with Facebook; API_BASE_URL/api/auth/social/facebook/callback when empty |
| `OAUTH_TWITTER_CLIENT_ID` | empty | Client id of the Twitter OAuth application; the provider is off when empty |
| `OAUTH_TWITTER_CLIENT_SECRET` | empty | Client secret of the Twitter OAuth application |
| `OAUTH_TWITTER_REDIRECT_URI` | empty | Redirect URI registered with Twitter; API_BASE_URL/api/auth/social/twitter/callback when empty |
| `OAUTH_FACEBOOK_GRAPH_API_VERSION` | `v19.0` | Version of the Facebook Graph API |
| `OAUTH_PROVIDER_BASE_URL` | empty | Base URL of a stand-in for the four providers (`/<provider>/token`, `/<provider>/userinfo` and, for GitHub, `/<provider>/emails`); empty talks to the real providers; refused in prod |
| `OAUTH_PROVIDER_HTTP_CONNECT_TIMEOUT_MS` | `1500` | Milliseconds to open a connection to a provider |
| `OAUTH_PROVIDER_HTTP_MAX_RETRIES` | `1` | Retries of a failed provider call |
| `OAUTH_PROVIDER_HTTP_TIMEOUT_MS` | `5000` | Milliseconds a provider call may take |
| `OAUTH_SOCIAL_LINK_REDIRECT_PATH` | `/settings/social-networks` | Frontend path that a social account linking returns to |
| `PASSKEY_RP_ID` | `localhost` | Relying party id, the registrable domain of the frontend |
| `PASSKEY_RP_NAME` | `VilnaCRM User Service` | Relying party name shown by the authenticator |
| `PASSKEY_ALLOWED_ORIGINS` | `http://localhost,https://localhost,http://localhost:8080` | Comma-separated origins that may start a passkey ceremony |
| `PASSKEY_TIMEOUT_SECONDS` | `300` | Seconds a ceremony may take in the browser |
| `PASSKEY_CHALLENGE_TTL_SECONDS` | `300` | Seconds a challenge stays valid |
| `PASSKEY_PRODUCTION_TRAFFIC_ENABLED` | `false` | Whether passkeys are open to production traffic |
| `PASSKEY_PRODUCTION_MONITORING_READY` | `false` | Whether the passkey monitoring is in place, which production traffic requires |
| `AVATAR_STORAGE_DRIVER` | `s3` | Where avatars are stored: s3 (an S3-compatible object store) or local (a directory) |
| `AVATAR_S3_BUCKET` | empty | Bucket of the object store |
| `AVATAR_S3_REGION` | `eu-central-1` | Region of the object store (`auto` for Cloudflare R2) |
| `AVATAR_S3_ENDPOINT` | empty | Endpoint of the object store (in test and production the Cloudflare R2 endpoint `https://<account>.r2.cloudflarestorage.com`); the regional endpoint when empty, which `prod` refuses with the `s3` driver |
| `AVATAR_S3_USE_PATH_STYLE` | `false` | Whether bucket names go in the path instead of the host |
| `AVATAR_S3_PREFIX` | `avatars/` | Key prefix of every avatar |
| `AVATAR_S3_ACCESS_KEY_ID` | empty | Access key id of the object store |
| `AVATAR_S3_SECRET_ACCESS_KEY` | empty | Secret access key of the object store |
| `AVATAR_STORAGE_PATH` | `/srv/app/var/avatars` | Directory of the local driver |
| `AVATAR_PUBLIC_BASE_URL` | `https://cdn.example.com` | Public base URL that an avatar is served from |
| `AVATAR_MAX_BYTES` | `2097152` | Largest upload in bytes |
| `AVATAR_MAX_DIMENSION` | `4096` | Largest width or height of an upload in pixels |
| `AVATAR_MAX_PIXELS` | `16000000` | Largest number of pixels of an upload |
| `MAIL_SENDER` | `vilnaCRM@example.com` | Address that every mail is sent from |
| `SMTP_HOST` | `mailer` | Host of the SMTP relay (PHP MAILER_DSN) |
| `SMTP_PORT` | `1025` | Port of the SMTP relay |
| `SMTP_USERNAME` | empty | User name at the SMTP relay; no authentication when empty |
| `SMTP_PASSWORD` | empty | Password at the SMTP relay |
| `SMTP_ENCRYPTION` | `none` | Transport security of the SMTP relay: none, starttls or tls; `none` is refused in prod |
| `SMTP_TIMEOUT` | `5s` | Timeout of one SMTP exchange |
| `MAIL_PAYLOAD_ENCRYPTION_KEY` | empty | Key that encrypts the payload of a pending mail; a non-development value is required in prod |
| `KAFKA_BOOTSTRAP_SERVERS` | `kafka:9092` | Comma-separated bootstrap servers of the Kafka cluster |
| `KAFKA_CLIENT_ID` | `user-service` | Client id the service presents to Kafka |
| `KAFKA_SECURITY_PROTOCOL` | `plaintext` | Security protocol: plaintext, ssl, sasl_plaintext or sasl_ssl |
| `KAFKA_SASL_MECHANISM` | empty | SASL mechanism when the protocol is a SASL one |
| `KAFKA_SASL_USERNAME` | empty | SASL user name |
| `KAFKA_SASL_PASSWORD` | empty | SASL password |
| `KAFKA_SSL_CA_FILE` | empty | PEM file of the certificate authority of the brokers, trusted in place of the public ones with `ssl` and `sasl_ssl`; the public ones when empty. A file without a certificate stops the start |
| `KAFKA_NOTIFICATION_TOPIC` | `notifications` | Topic of the account notifications |
| `KAFKA_EVENTS_TOPIC` | `user.events.v1` | Topic of the domain events |
| `KAFKA_CONSUMER_GROUP` | `user-service` | Consumer group of the consumers of this service |
| `KAFKA_DELIVERY_TIMEOUT_MS` | `5000` | Milliseconds a produced message may take to be acknowledged |
| `KAFKA_RETRY_DELAY_MS` | `60000` | Milliseconds before a failed message is retried (PHP MESSENGER_RETRY_DELAY_MS) |
| `ACCOUNT_NOTIFICATIONS_ENABLED` | `false` | Whether account notifications are published |
| `PROCESSED_MESSAGE_TTL_SECONDS` | `604800` | Seconds a processed message is remembered for idempotence |
| `PROCESSED_MESSAGE_LEASE_SECONDS` | `300` | Seconds a message being processed is leased to one worker |
| `OUTBOX_BATCH_SIZE` | `100` | Outbox rows the relay claims and publishes per round (at most one row of a key per round) |
| `OUTBOX_LEASE_MS` | `30000` | Milliseconds the relay holds the outbox rows it claimed; longer than `KAFKA_DELIVERY_TIMEOUT_MS` (`0` and a value that does not exceed it are rejected). Rows whose lease ran out are claimed again by any relay |
| `OUTBOX_POLL_INTERVAL_MS` | `1000` | Milliseconds the relay waits when a round found nothing to publish or the broker failed |
| `WORKER_HEARTBEAT_FILE` | `/tmp/user-service-worker.heartbeat` | File that a worker loop touches once per round; `service healthcheck --worker` reads its age |
| `MAIL_RELAY_CONCURRENCY` | `8` (integer 1 to 64) | Mails that `service mail-relay` sends at once; each delivery takes a pooled connection per statement, and one connection is kept free as a safety margin (the claim runs serially in the loop), so a value above `DATABASE_MAX_CONNECTIONS` minus 1, but never below 1, is rejected (a pool of one connection still accepts 1) (the chart gives the mail relay 10). When unset and the pool is smaller, the relay lowers the default to that limit and logs a warning |
| `WORKER_HEARTBEAT_MAX_AGE_SECONDS` | `60` | Seconds after which the heartbeat file of a worker counts as stale |
| `OUTBOX_PUBLISHED_RETENTION_DAYS` | `14` | Days a published outbox row is kept before `reap` removes it |
| `UNCONFIRMED_ACCOUNT_TTL` | `2592000` | Seconds, 86400 to 31536000 (30 days by default), an account may stay unconfirmed before `reap` removes it through the removal of an account (sessions, passkeys, provider accounts, OAuth credentials, reset tokens, e-mail changes and the avatar go with it, and `user.deleted` is published). Only the confirmation mail and the completion of an e-mail change confirm an account |
| `CONSUMER_MAX_ATTEMPTS` | `3` | Handling attempts of one message, the first included, before it goes to the dead-letter topic |
| `CONSUMER_POLL_WAIT_MS` | `1000` | Milliseconds one poll of the consumer waits for records, and its rest after a failed poll |
| `FEATURE_FLAGS_OFREP_URL` | empty | Base URL of the OFREP flag relay; every flag takes its default when empty. Not checked for TLS: the production values use `http://` for the in-cluster relay, the one cleartext exception (docs/operations.md) |
| `FEATURE_FLAGS_TIMEOUT` | `200ms` | Timeout of one flag evaluation |
| `GATEWAY_CLIENT_IP_HEADER` | `x-forwarded-for` | Header in which the trusted gateway passes the client address (PHP TRUSTED_HEADERS) |
| `GATEWAY_TRUSTED_CIDRS` | `127.0.0.1/32` | Comma-separated networks of the gateway peers that are trusted (PHP TRUSTED_PROXIES) |
| `USER_BATCH_MAX_SIZE` | `100` | Largest number of users in one batch registration |
| `USER_INSERT_BATCH_SIZE` | `5000` | Number of users written to the database in one statement of a batch |
| `SIGNUP_MAIL_DAILY_LIMIT` | `200` | Sign-up mails (confirmation mails, their resends and the three mails of an address change) of all clients together that one day in UTC may order, 0 to 1000000; `0` is no limit and counts nothing. The next sign-up, resend or address change is `429` `SIGNUP_DAILY_LIMIT_REACHED` until midnight UTC. Password resets and their notices do not count. The default leaves them 100 of the 300 mails a day of the mail relay |
| `SIGNUP_MAIL_RECIPIENT_DAILY_LIMIT` | `5` | The same mails that one day in UTC may order for one address that a caller chose (the notices of an address change to the present address do not count), 0 to 1000000; `0` is no limit and counts nothing. The next one is `429` `SIGNUP_RECIPIENT_LIMIT_REACHED` until midnight UTC |
| `GRAPHQL_MAX_ROOT_MUTATIONS` | `10` | Mutations that one GraphQL document may ask for, 1 to 1000; root fields are counted with every alias and fragment spread, over all mutation operations of the document. A document over it runs nothing and answers an error with `extensions.code` `TOO_MANY_MUTATIONS`; a mutation that shares its response name with another root field is refused with `REPEATED_MUTATION`. A document of any kind is refused with `DOCUMENT_TOO_LARGE` when it has more than 5,000 parts (operations, fragments, selections, directives, arguments, definitions and uses of variables; each spread counts the parts of its fragment again, and each selection counts once more for every fragment around it), 100,000 argument values with the variables written out, 8 arguments on one field or directive, 64 levels or 128 characters in a name, or a block string that does not end; these bounds are fixed |
| `HTTP_MAX_CONNECTIONS` | `768` | Open connections of the API listener, 1 to 1000000. At the cap no connection is accepted until one closes: a new client waits in the accept backlog of the kernel, and no connection is reset. The connections of the management port are not counted. Gauge: `user_service_http_open_connections`. The default is about twice the load-test peak of 400 and fits the 320 MiB limit of the web pod in test and production: at 768 connections the process held 74 MiB with idle ones, 131 MiB with request heads near their largest size and 253 MiB with 64 KiB of an unfinished body on each, which leaves room for the password hashes. A connection buffers at most 64 KiB of a request head; a longer head is answered 431. Raise the memory limit with the value, and the threshold of the alert `UserServiceConnectionsNearCap`. While the process shuts down, clients still in the accept backlog are not served |
| `PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS` | `3` | Requests the password_reset limiter allows per interval |
| `PASSWORD_RESET_RATE_LIMIT_INTERVAL` | `1 hour` | Interval of the password_reset limiter, such as "1 minute" |
| `PASSWORD_RESET_IP_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the password_reset_ip limiter allows per interval |
| `PASSWORD_RESET_IP_RATE_LIMIT_INTERVAL` | `1 hour` | Interval of the password_reset_ip limiter, such as "1 minute" |
| `PASSWORD_RESET_CONFIRM_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the password_reset_confirm limiter allows per interval |
| `PASSWORD_RESET_CONFIRM_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the password_reset_confirm limiter, such as "1 minute" |
| `GLOBAL_API_ANONYMOUS_RATE_LIMIT_MAX_REQUESTS` | `100` | Requests the global_api_anonymous limiter allows per interval |
| `GLOBAL_API_ANONYMOUS_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the global_api_anonymous limiter, such as "1 minute" |
| `GLOBAL_API_AUTHENTICATED_RATE_LIMIT_MAX_REQUESTS` | `300` | Requests the global_api_authenticated limiter allows per interval |
| `GLOBAL_API_AUTHENTICATED_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the global_api_authenticated limiter, such as "1 minute" |
| `REGISTRATION_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the registration limiter allows per interval |
| `REGISTRATION_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the registration limiter, such as "1 minute" |
| `OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the oauth_social_callback limiter allows per interval |
| `OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the oauth_social_callback limiter, such as "1 minute" |
| `OAUTH_SOCIAL_INITIATE_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the oauth_social_initiate limiter allows per interval |
| `OAUTH_SOCIAL_INITIATE_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the oauth_social_initiate limiter, such as "1 minute" |
| `OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the oauth_token limiter allows per interval |
| `OAUTH_TOKEN_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the oauth_token limiter, such as "1 minute" |
| `SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the signin_ip limiter allows per interval |
| `SIGNIN_IP_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the signin_ip limiter, such as "1 minute" |
| `SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the signin_email limiter allows per interval |
| `SIGNIN_EMAIL_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the signin_email limiter, such as "1 minute" |
| `TWOFA_VERIFICATION_USER_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the twofa_verification_user limiter allows per interval |
| `TWOFA_VERIFICATION_USER_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the twofa_verification_user limiter, such as "1 minute" |
| `TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the twofa_verification_ip limiter allows per interval |
| `TWOFA_VERIFICATION_IP_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the twofa_verification_ip limiter, such as "1 minute" |
| `TWOFA_SETUP_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the twofa_setup limiter allows per interval |
| `TWOFA_SETUP_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the twofa_setup limiter, such as "1 minute" |
| `TWOFA_CONFIRM_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the twofa_confirm limiter allows per interval |
| `TWOFA_CONFIRM_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the twofa_confirm limiter, such as "1 minute" |
| `TWOFA_DISABLE_RATE_LIMIT_MAX_REQUESTS` | `3` | Requests the twofa_disable limiter allows per interval |
| `TWOFA_DISABLE_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the twofa_disable limiter, such as "1 minute" |
| `EMAIL_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the email_confirmation limiter allows per interval |
| `EMAIL_CONFIRMATION_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the email_confirmation limiter, such as "1 minute" |
| `USER_COLLECTION_RATE_LIMIT_MAX_REQUESTS` | `30` | Requests the user_collection limiter allows per interval |
| `USER_COLLECTION_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the user_collection limiter, such as "1 minute" |
| `USER_UPDATE_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the user_update limiter allows per interval |
| `USER_UPDATE_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the user_update limiter, such as "1 minute" |
| `USER_DELETE_RATE_LIMIT_MAX_REQUESTS` | `3` | Requests the user_delete limiter allows per interval |
| `USER_DELETE_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the user_delete limiter, such as "1 minute" |
| `USER_AVATAR_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the user_avatar limiter allows per interval |
| `USER_AVATAR_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the user_avatar limiter, such as "1 minute" |
| `RESEND_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS` | `3` | Requests the resend_confirmation limiter allows per interval |
| `RESEND_CONFIRMATION_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the resend_confirmation limiter, such as "1 minute" |
| `RESEND_CONFIRMATION_TARGET_RATE_LIMIT_MAX_REQUESTS` | `3` | Requests the resend_confirmation_target limiter allows per interval |
| `RESEND_CONFIRMATION_TARGET_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the resend_confirmation_target limiter, such as "1 minute" |
| `RECOVERY_CODES_RATE_LIMIT_MAX_REQUESTS` | `3` | Requests the recovery_codes limiter allows per interval |
| `RECOVERY_CODES_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the recovery_codes limiter, such as "1 minute" |
| `SOCIAL_LINK_START_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the social_link_start limiter allows per interval |
| `SOCIAL_LINK_START_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the social_link_start limiter, such as "1 minute" |
| `SOCIAL_UNLINK_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the social_unlink limiter allows per interval |
| `SOCIAL_UNLINK_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the social_unlink limiter, such as "1 minute" |
| `SIGNOUT_RATE_LIMIT_MAX_REQUESTS` | `10` | Requests the signout limiter allows per interval |
| `SIGNOUT_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the signout limiter, such as "1 minute" |
| `SIGNOUT_ALL_RATE_LIMIT_MAX_REQUESTS` | `5` | Requests the signout_all limiter allows per interval |
| `SIGNOUT_ALL_RATE_LIMIT_INTERVAL` | `1 minute` | Interval of the signout_all limiter, such as "1 minute" |
| `SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS` | `20` | Sign-ups, resends of the confirmation and address changes that one client address (an IPv6 `/64`) may ask for per interval; the next one is `429` `SIGNUP_CLIENT_LIMIT_REACHED` ([operations.md](operations.md#sign-up-consent-and-the-daily-mail-limits)) |
| `SIGNUP_MAIL_IP_RATE_LIMIT_INTERVAL` | `1 day` | Interval of the signup_mail_ip limiter, such as "1 day" |
| `EMAIL_CHANGE_USER_RATE_LIMIT_MAX_REQUESTS` | `3` | Address changes that one account may ask for per interval; the next one is `429` `EMAIL_CHANGE_LIMIT_REACHED` ([operations.md](operations.md#sign-up-consent-and-the-daily-mail-limits)) |
| `EMAIL_CHANGE_USER_RATE_LIMIT_INTERVAL` | `1 day` | Interval of the email_change_user limiter, such as "1 day" |

## Compose and local stack

| Name | Type | Default | Required | Consumer | PHP name |
| --- | --- | --- | --- | --- | --- |
| `DB_VERSION` | string | `19` | no | compose (the PostgreSQL major version of the image tag) | `DB_VERSION` |
| `DB_HOST` | host name | `localhost` | no | `.env` interpolation; compose sets `database` inside containers | host part of `DB_URL` |
| `DB_PORT` | integer | `5432` | no | compose (the host port of `database`); `.env` interpolation; compose sets `5432`, the port inside the compose network, in the `app` and `migrate` containers, so a changed host port does not change their URL | `DB_PORT` |
| `DB_NAME` | string | `app` | no | compose (the database that the image creates and the init script hands to `DB_USER`); `.env` interpolation | `DB_NAME` |
| `DB_USER` | string | `app` | no | compose (the application login, which owns `DB_NAME`, may create databases and open `postgres`, and opens no other database); `.env` interpolation | `DB_USER` |
| `DB_PASSWORD` | string | `local-dev-only` | no | compose; `.env` interpolation | `DB_PASSWORD` |
| `DB_TEST_USER` | string | `app_tester` | no | compose (the login of the tests: it may create databases and open `postgres`, like `DB_USER`, but it owns no application database); `.env.test` interpolation | none |
| `DB_TEST_PASSWORD` | string | `local-dev-only` | no | compose; `.env.test` interpolation | none |
| `DB_ADMIN_PASSWORD` | string | `local-dev-only` | no | compose: the password of the `postgres` administrator, which only the `database` service uses | none |
| `POOLER_PORT` | integer | `6432` | no | compose (the host port of the PgBouncer of the profile `pooler`) | none |
| `VALKEY_PORT` | integer | `6379` | no | compose (the host port of `valkey`); `.env` interpolation of `VALKEY_URL` | none |
| `VALKEY_ACL_PORT` | integer | `6380` | no | compose (the host port of `valkey-acl`, profile `secured`); `.env` interpolation of `VALKEY_ACL_ADDR` | none |
| `VALKEY_ACL_ADDR` | host and port | `localhost:6380` | no | the integration tests of the Valkey client; compose sets `valkey-acl:6379` in the `app` container | none |
| `VALKEY_TLS_PORT` | integer | `6381` | no | compose (the host port of `valkey-tls`, profile `secured`); `.env` interpolation of `VALKEY_TLS_ADDR` | none |
| `VALKEY_TLS_ADDR` | host and port | `localhost:6381` | no | the integration tests of the Valkey client; compose sets `valkey-tls:6379` in the `app` container | none |
| `KAFKA_PORT` | integer | `9095` | no | compose (the host port of the `EXTERNAL` listener of `kafka`, which it also advertises); `.env` interpolation of `KAFKA_BOOTSTRAP_SERVERS` | none |
| `MAILPIT_SMTP_PORT` | integer | `1025` | no | compose (the host port of the SMTP listener of `mailpit`); `.env` interpolation of `SMTP_PORT` | none |
| `MAILPIT_UI_PORT` | integer | `8025` | no | compose (the host port of the Mailpit web interface and API) | none |
| `MINIO_PORT` | integer | `9000` | no | compose (the host port of the S3 API of `minio`); `.env` interpolation of `AVATAR_S3_ENDPOINT` | none |
| `OBJECT_STORE_USER` | string | `users-dev` | no | compose (the root user of `minio`); `.env` interpolation of `AVATAR_S3_ACCESS_KEY_ID` | none |
| `OBJECT_STORE_PASSWORD` | string | `local-dev-only` | no | compose (the root password of `minio`); `.env` interpolation of `AVATAR_S3_SECRET_ACCESS_KEY` | none |
| `FLAGS_PORT` | integer | `1031` | no | compose (the host port of the GO Feature Flag relay); `.env` interpolation of `FEATURE_FLAGS_OFREP_URL` | none |
| `STRUCTURIZR_PORT` | integer | `8080` | no | compose | `STRUCTURIZR_PORT` |
| `GITHUB_TOKEN` | token | unset | no | compose: the source of the build secret `github_token` of the development image; raises the rate limit of the tool downloads | none |

## Test seeds

The two seeds are test settings, not service settings. Cargo passes them to every test process from `[env]` of `.cargo/config.toml`, and a value set by the caller wins. `make` forwards both into the development container. The other two rows are build settings from the same `[env]` table.

| Name | Type | Default | Required | Consumer | PHP name |
| --- | --- | --- | --- | --- | --- |
| `TEST_SEED` | unsigned 64-bit integer | `20261110`, the seed recorded in `.cargo/config.toml` | no | `test_support::seed::TestRng` | none (the PHP data was unseeded) |
| `PROPTEST_RNG_SEED` | unsigned 64-bit integer | `20261110`, recorded in `.cargo/config.toml` | no | property tests (`proptest` reads it) | none |
| `SQLX_OFFLINE` | `true` | `true` from `.cargo/config.toml` | no | sqlx macros at build time | none |
| `SWAGGER_UI_DOWNLOAD_URL` | `vendored-only` | `vendored-only` from `.cargo/config.toml` | no | the build script of `utoipa-swagger-ui`: with the `vendored` feature it uses the embedded assets and ignores the value; without the feature the build stops instead of downloading Swagger UI (FR8) | none |

## Make variables

Every variable a caller may set, except `PROJECT_NAME` (see below the table), is declared with `?=` in the `Makefile` or in one of its two fragments, so the caller's value always wins. Pass them on the command line (`make start BUILD_IMAGE=0`) or through the environment. `TEST_SEED` and `PROPTEST_RNG_SEED` are not Make variables; see the seeds above.

| Name | Default | Consumer | PHP name |
| --- | --- | --- | --- |
| `COMPOSE_PROJECT_NAME` | `$(PROJECT_NAME)`; a value set by the caller is kept | exported to Compose | none |
| `RUN_IN_CONTAINER` | empty | `1` or `true`: targets of class TOOL run in the `app` container | none |
| `CI` | from the environment | non-empty: native mode is forced, `COMPOSE_PROFILES` defaults to empty and `CARGO_BUILD_WARNINGS=deny` is exported | `CI` |
| `IN_DEV_CONTAINER` | from the environment (`1` in the `app` container of the development environment) | native mode is forced; `ensure-deps` and `ensure-database` start nothing | none |
| `CARGO_BUILD_WARNINGS` | `deny` when `CI` is set and inside `make ci` and `make ci-full`; otherwise from the environment | Cargo's `build.warnings`; unset again for cargo-mutants | none |
| `DOCKER` | `docker` | exported; container engine command, also used by the scripts | `DOCKER` |
| `DOCKER_COMPOSE` | `docker compose` | exported; Compose command, also used by the scripts | `DOCKER_COMPOSE` |
| `HOST_UID` | `$(shell id -u)` | exported; user of the development container and of `docker run` tools | none |
| `HOST_GID` | `$(shell id -g)` | exported; group of the development container and of `docker run` tools | none |
| `COMPOSE_PROFILES` | `docs` (empty when `CI` is set) | exported; `docs` starts the Structurizr viewer | none |
| `APP_IMAGE` | `$(PROJECT_NAME)-app:prod` | exported; image name used by the compose files | none |
| `DEV_IMAGE` | `$(PROJECT_NAME)-app:dev` | exported; image name used by the compose files | none |
| `BUILD_IMAGE` | `1` | exported; `0`: `start`, `build-prod-image` and the isolated-environment wrapper use images that are already built and pass `--no-build` | none |
| `DEPS` | `database valkey kafka kafka-init mailpit minio minio-init flags` | compose services that `start-deps` starts | none |
| `base_ref` | `origin/main` | base of `validate-configuration`, `openapi-diff`, `graphql-diff` and `mutation-tests-diff` (on demand) | `base_ref` |
| `CONFIG_CHANGE_APPROVED` | empty | `true` waives the approval of a protected-configuration change (set by CI from the label) | none |
| `BREAKING_CHANGE_APPROVED` | empty | `true` waives the approval of a breaking API change (set by CI from the label) | none |
| `LOAD_TEST_PROJECT` | `$(PROJECT_NAME)-load` | exported; compose project of the isolated production-image environment | none |
| `LOAD_TEST_APP_PORT` | `18081` | exported; host port of the service in that environment | none |
| `LOAD_TEST_MAILPIT_PORT` | `18025` | exported; host port of the web API of Mailpit in that environment, read by the mail scenarios of `tests/Load` | none |
| `SITE_URL` | empty | the deployed site that the `test-deployed-*` targets test, an `https` address | `SITE_URL` |
| `ALLOW_HTTP` | empty | `1` admits an `http` address in `SITE_URL`, for a local service | none |
| `SCHEMATHESIS_URL` | `http://localhost:$(LOAD_TEST_APP_PORT)` | target of Schemathesis; when the caller sets it nothing is started | `SCHEMATHESIS_URL` |
| `scenario` | empty | parameter of `execute-load-tests-script` | `scenario` |
| `runSmoke` | `true` | parameter of `execute-load-tests-script` | `runSmoke` |
| `runAverage` | `true` | parameter of `execute-load-tests-script` | `runAverage` |
| `runStress` | `true` | parameter of `execute-load-tests-script` | `runStress` |
| `runSpike` | `true` | parameter of `execute-load-tests-script` | `runSpike` |
| `name` | empty | parameter of `create-migration` (snake_case description) | none |
| `group` | empty | parameter of `new-context` | none |
| `context` | empty | parameter of `new-context` | none |
| `MUTANTS_SHARD` | empty | `k/n`: adds `--shard k/n` to `mutation-tests` and `mutation-tests-diff` (on demand) | none |
| `MUTANTS_IN_PLACE` | empty | set by the scheduled run only: exactly `1` adds `--in-place` to `mutation-tests` and `mutation-tests-diff`, so cargo-mutants builds in the checkout and reuses the restored `target/` (NFR40); any other value adds nothing. Leave it unset locally: in place, cargo-mutants rewrites source files of the working tree while it runs | none |
| `ARCH_ARGS` | empty | test hook of the negative Bats tests (`architecture`) | none |
| `DENY_ARGS` | empty | test hook of the negative Bats tests (`check-security`) | none |
| `BATS_PATH` | `tests/CLI/bats` | test hook: the suite `bats` runs | none |
| `BATS_ARGS` | empty | extra arguments of `bats`, for example a tag filter | none |
| `DOCKERFILES` | `Dockerfile` | test hook: the files `lint-docker` checks | none |
| `IMAGE_TO_SCAN` | empty | test hook: the image `image-scan` scans instead of the production image | none |
| `OPENAPI_DIFF_IMAGE` | the pinned oasdiff image | overrides the image of `openapi-diff`; the PHP variable name is kept | `OPENAPI_DIFF_IMAGE` |
| `CI_STAGES` | the five stages of `make ci-full` | stages run by `ci-full`; lets Bats test the aggregate without running it | none |
| `CI_JOBS` | `2` | number of stages that the fast `make ci` runs side by side after the preflight stage; `1` runs them in sequence | none |
| `IMAGE_PROFILE` | empty | `release`: a local `build-prod-image` keeps the production profile of `Cargo.toml` (fat LTO, one codegen unit) instead of thin LTO; `make ci-full` and `make ci-delivery` set it | none |
| `LOCAL_IMAGE_BUILD_ARGS` | `--build-arg RELEASE_LTO=thin --build-arg RELEASE_CODEGEN_UNITS=16` when `CI` is empty and `IMAGE_PROFILE` is not `release`, else empty | extra `docker build` arguments of `build-prod-image`; GitHub builds the image without them | none |
| `SECRETS_SCAN_ARGS` | `--since $(base_ref)` when `CI` is empty, else empty | arguments of `scripts/secrets-scan.sh`; a local scan covers the commits since `base_ref` and the working files, CI and `make ci-full` scan the full history | none |
| `HELM_CHART_DIR` | `deploy/chart` | the Helm chart that `helm-test`, `observability-lint` and `check-gate-lanes` check | none |
| `BMALPH_PLATFORM` | `claude-code` | parameter of the bmalph targets (`claude-code` or `codex`) | none |
| `BMALPH_DRY_RUN` | `false` | `true`: the bmalph targets preview without changing files | none |
| `SCCACHE` | empty | `0` switches off the sccache wrapper below | none |
| `RUSTC_WRAPPER` | `sccache` when `sccache` is on the `PATH` and `SCCACHE` is not `0`, else unset | exported; cargo compiles through the wrapper, so dependencies compiled once are reused by other target directories, checkouts and branches; a caller's value wins. Native runs only: `RUN_IN_CONTAINER=1` does not forward it and the development image has no sccache | none |

Four names that the `Makefile` computes are not rows of the table, because the drift check keeps the table equal to the `?=` declarations. `PROJECT_NAME` is the Compose project name and the prefix of the image names: the caller's `COMPOSE_PROJECT_NAME` when set, else the checkout directory name, lower-cased with characters outside `a-z0-9_-` replaced by `-`; a value from the command line or the environment wins. `EXEC` is the prefix of every class TOOL command: empty, or `docker compose exec -T --user <uid>:<gid> -e … app`; it is computed and not meant to be set. `EXEC_ENV` lists the variables that `EXEC` forwards into the container (`TEST_SEED PROPTEST_RNG_SEED CONFIG_CHANGE_APPROVED CARGO_BUILD_WARNINGS DATABASE_STATEMENT_TIMEOUT`; the last one lets `DATABASE_STATEMENT_TIMEOUT=30m make migrate` reach the container). `TEST_ENV` is the prefix of commands that need the test configuration (`env -u DATABASE_URL scripts/with-env.sh .env .env.test --`): the caller's `DATABASE_URL` is removed first, so the test targets always use the database of `.env.test` (see "Committed environment files").

## PHP-to-Rust name mapping

| PHP name | Rust name | Note |
| --- | --- | --- |
| `DB_URL` | `DATABASE_URL` | the URL is built from the `DB_*` parts in `.env` |
| `APP_ENV`, `DB_VERSION`, `DB_PORT`, `DB_NAME`, `DB_USER`, `DB_PASSWORD`, `STRUCTURIZR_PORT` | same names | kept (`DB_NAME` and `DB_USER` default to `app`) |

PHP variables that are not carried over: the variables of the PHP queue client (mail now goes through SMTP and domain events through the Kafka client `rdkafka`, configured by `SMTP_*` and `KAFKA_*`), `EMAIL_QUEUE_NAME`, `MESSENGER_TRANSPORT_DSN`, `CADDY_MERCURE_JWT_SECRET`, `SERVER_NAME`, `APP_RUNTIME_HTTP_ENV`, `XDEBUG_MODE`, `KERNEL_CLASS`, `PANTHER_*`, `SYMFONY_DEPRECATIONS_HELPER`, `LOAD_TEST_CONFIG`, `HTTP_PORT`, `HTTPS_PORT` and `HTTP3_PORT`. The framework, the mail queue, Mercure, the Caddy server and the PHP debugger have no counterpart in the Rust service.

## Committed environment files

`.env` and `.env.test` are tracked and are not git-ignored. They hold placeholders for the local compose stack only: nothing in them is a secret, and a value must never be reused outside a developer machine.

- `.env` holds the development defaults, for the compose stack and for `cargo run -p service -- serve`.
- `.env.test` holds only the values that differ from `.env` (`APP_ENV=test`, `LOG_LEVEL=warn` and a `DATABASE_URL` of the test login that ends in `_test`), so each value is defined in one place. It is always read after `.env`.
- `${NAME}` references are resolved by the service (`dotenvy`), by Docker Compose and by `scripts/with-env.sh`, and in all three a value already present in the process environment wins. That is how the same file works on a host (`localhost`) and inside a container, where compose sets `DB_HOST=database`, the in-network port `DB_PORT=5432` and the in-network URLs of Valkey, Kafka, the SMTP relay, the object store and the flag relay, so a host port changed in `.env` changes only what compose publishes.
- The test targets run with the variables of `.env` and then of `.env.test` exported (`env -u DATABASE_URL scripts/with-env.sh .env .env.test --`); a variable the caller has already set overrides both, with one exception: `DATABASE_URL` is removed from the caller's environment first, so the test targets always use the `_test` database of `.env.test` and never the database that a `DATABASE_URL` exported in the shell names (for `sqlx-cli`, for example). To move the test database, set `DB_PORT`, `DB_HOST` or `DB_NAME`: the URL of `.env.test` is built from them. `scripts/setup-test-db.sh`, which drops and recreates its database, additionally refuses with status 2 any database whose name does not end in `_test`. The `Makefile` includes neither file.
- `scripts/with-env.sh` reads a value like the service and Compose do, for the forms the three read the same way: `NAME=value`, a value in double quotes (`\"`, `\\` and `\n` are unescaped) or in single quotes (literal), and an inline comment after whitespace (`NAME=value # comment`). It refuses with status 2 the forms they read differently: an unquoted value that holds whitespace, a quote or a backslash, a `$` that does not start `${NAME}`, an unknown escape, a quote that does not close on its line, and a comment right after the `=`. Write such a value in quotes.
- Sourcing a file in a shell (`set -a; . ./.env`) overrides the caller's values and must not be used.
- The production image contains no env file. Supply every required variable at run time: `DATABASE_URL`, `FRONTEND_BASE_URL` and the four keys of production (`APP_SECRET`, `OAUTH_ENCRYPTION_KEY`, `TWO_FACTOR_ENCRYPTION_KEY`, `MAIL_PAYLOAD_ENCRYPTION_KEY`) have no usable default.
