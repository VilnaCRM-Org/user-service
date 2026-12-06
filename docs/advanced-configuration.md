Welcome to the Advanced Configuration Guide for the User Service. This guide is designed to help you customize and optimize your setup beyond the basic installation steps.

## Environment Variables

### Configuration

The User Service utilizes environment variables for configuration to ensure that sensitive information is not hard-coded into the application. Here are the environment variables you can configure:

#### Core Application

- `APP_ENV`: Specifies the environment in which the application is running (e.g., `dev`, `test`, `prod`).
- `APP_SECRET`: A secret key used for cryptographic purposes, such as generating CSRF tokens or signing cookies. The committed `.env` value is a development default: in `APP_ENV=prod` the application refuses to serve requests or run commands while it is empty or equals that default, so set it through deployment secrets (see [Production Secrets Boot Guard](security.md#production-secrets-boot-guard)).
- `API_BASE_URL`: The base URL of the API (e.g., `https://localhost`).
- `FRONTEND_BASE_URL`: The origin of the CRM frontend (e.g., `http://localhost:3000` locally, `https://app.vilnacrm.com` in production). E-mail links such as `<FRONTEND_BASE_URL>/password-reset?token=...` and `<FRONTEND_BASE_URL>/confirm-email?token=...` (e-mail confirmation, valid 24 hours; the CRM must serve that page, and opening it must call `confirmUser`/`PATCH /api/users/confirm` explicitly) are built from it. The committed `.env` leaves it empty on purpose (fail-closed: `composer dump-env prod` bakes `.env` into the image). It must be an absolute `http(s)` origin without path, query, fragment or credentials. Do not reuse `API_BASE_URL`, which also builds the OAuth callback URIs.
  - **Kubernetes:** set it in the Deployment/ConfigMap of BOTH the web and the messenger-worker pods. A missing or invalid value breaks ALL domain-event handling, not only password reset, because the event bus builds every subscriber.
- `API_URL`: The public API URL (e.g., `https://api.vilnacrm.com`).
- `API_PREFIX`: The API route prefix (e.g., `/api`).

#### Database

- `DATABASE_URL`: The URL for connecting to the MariaDB/MySQL database, including credentials, host, port, and database name (e.g., `mysql://root:root@database:3306/db?serverVersion=11.4`).
- `MONGODB_URL`: The MongoDB connection URI. For TLS-enabled MongoDB, pass `tls` and `tlsCAFile` in `MONGODB_URL`. Local MongoDB uses its own URI without TLS. In `APP_ENV=prod` its password must be non-empty and different from the committed `secret`, otherwise the application refuses to serve requests or run commands (see [Production Secrets Boot Guard](security.md#production-secrets-boot-guard)). `MONGODB_PASSWORD` only initialises the local Compose MongoDB container; the application reads the password from `MONGODB_URL`.
- `USER_INSERT_BATCH_SIZE`: The size of a batch for bulk user inserts to the database.

The base Compose production image listens on HTTP port 80 for a TLS-terminating
load balancer. The development override publishes HTTPS and HTTP/3 on port 443.

#### Redis

- `REDIS_URL`: The URL for connecting to the Redis server (e.g., `redis://redis:6379/0`).

#### AWS SQS / LocalStack

- `AWS_SQS_VERSION`: The AWS SQS API version.
- `AWS_SQS_REGION`: The AWS region for SQS.
- `AWS_SQS_ENDPOINT_BASE`: The LocalStack endpoint base for `dev`, `test`, `load_test`, and `schemathesis`.
- `AWS_SQS_KEY`: The LocalStack access key for `dev`, `test`, `load_test`, and `schemathesis` only.
- `AWS_SQS_SECRET`: The LocalStack secret key for `dev`, `test`, `load_test`, and `schemathesis` only.
- `LOCALSTACK_PORT`: The port on which LocalStack is running.

#### Messenger Transports

- `SEND_EMAIL_TRANSPORT_DSN`: The DSN for the messenger transport used for sending emails via Amazon SQS.
- `FAILED_EMAIL_TRANSPORT_DSN`: The DSN for the messenger transport used for handling failed email deliveries.
- `INSERT_USER_BATCH_TRANSPORT_DSN`: The DSN for the messenger transport used for batch user inserts.
- `MESSENGER_CONSUMER_NAME`: The name identifier for the messenger consumer (overwritten by Supervisor).
- `NOTIFICATION_EVENTS_TRANSPORT_DSN`: The DSN of the Redis stream that relays account notification events to the worker that writes them to Kafka.
- `FAILED_NOTIFICATION_EVENTS_TRANSPORT_DSN`: The DSN of the failure transport for account notification events that exhausted their retries.
- `PROCESSED_MESSAGE_LEASE_SECONDS`: How long a worker holds the claim on a message it is processing (default `300`, 5 minutes). It must be longer than the slowest handler. A message held by another worker is rescheduled with a delay of this lease, without spending its Messenger retry budget; after a crash the claim can be taken over once the lease expires, and a worker that lost its lease can no longer complete or release the new claim (claim token). See [Idempotent consumers](design-and-architecture.md#idempotent-consumers).
- `PROCESSED_MESSAGE_TTL_SECONDS`: How long the key of a consumed message is kept after it succeeded, so that a redelivery is dropped (default `604800`, 7 days). Post-success redeliveries, including a manual `messenger:failed:retry` of a message that already succeeded, are de-duplicated only until this record expires. Set it longer than the longest post-success redelivery delay you support. Failed attempts release their claim and follow the transport's retry and failure policy. See [Idempotent consumers](design-and-architecture.md#idempotent-consumers).

#### Kafka event bus (account notification events)

- `ACCOUNT_NOTIFICATIONS_ENABLED`: Kill switch of the account notification events, `false` by default. Keep it `false` until notification-service filters by `userId` (its issue #16); otherwise every subscriber would receive every user's notifications.
- `KAFKA_BOOTSTRAP_SERVERS`: Comma-separated `host:port` list of Kafka brokers.
- `KAFKA_NOTIFICATION_TOPIC`: The single topic notification-service reads (its `KAFKA_TOPIC`); it must exist with one partition.
- `KAFKA_CLIENT_ID`: The client id of the producer.
- `KAFKA_SECURITY_PROTOCOL`: `plaintext`, `ssl`, `sasl_plaintext` or `sasl_ssl`.
- `KAFKA_SASL_MECHANISM`, `KAFKA_SASL_USERNAME`, `KAFKA_SASL_PASSWORD`: SASL settings, read only with a `sasl_*` protocol. Supply the password from a secret.
- `KAFKA_DELIVERY_TIMEOUT_MS`: How long the broker may take to acknowledge a record before the attempt fails and Messenger retries it.

See [Account Notification Events](notification-events.md) for the contract, retries and the redrive procedure.

#### Mailer

- `MAILCATCHER_SMTP_PORT`: The port on which the MailCatcher SMTP server is running.
- `MAILCATCHER_HTTP_PORT`: The port on which the MailCatcher HTTP server is running.
- `MAILER_DSN`: The DSN for the mailer, configured to use SMTP via MailCatcher.
- `MAIL_SENDER`: The email address used as the sender for outgoing emails.

#### OAuth 2.0

- `OAUTH_PRIVATE_KEY`: The path to the private key used for OAuth 2.0 authentication.
- `OAUTH_PUBLIC_KEY`: The path to the public key used for OAuth 2.0 authentication.
- `OAUTH_PASSPHRASE`: The passphrase used to decrypt the private key.
- `OAUTH_ENCRYPTION_KEY_TYPE`: Specifies the type of encryption key used, either `plain` or `defuse`.
- `OAUTH_ENCRYPTION_KEY`: OAuth token encryption key. Keep it empty in root `.env`; set it in environment-specific files or deployment secrets.
- `ACCESS_TOKEN_TTL`: The TTL for access tokens. Learn more [here](http://php.net/manual/en/dateinterval.construct.php#refsect1-dateinterval.construct-parameters).
- `REFRESH_TOKEN_TTL`: The TTL for refresh tokens. Learn more [here](http://php.net/manual/en/dateinterval.construct.php#refsect1-dateinterval.construct-parameters).
- `AUTH_CODE_TTL`: The TTL for authorization codes. Learn more [here](http://php.net/manual/en/dateinterval.construct.php#refsect1-dateinterval.construct-parameters).

In production, the application throws an explicit runtime configuration error if `OAUTH_ENCRYPTION_KEY` is empty.
Password grant is intentionally disabled (`enable_password_grant: false`, `grant_type=password` returns `400 unsupported_grant_type`); use `POST /api/signin` or the GraphQL `signInUser` mutation for passwords, and authorization code + PKCE or client credentials grants for OAuth clients.

#### Social sign-in

`SOCIAL_OAUTH_ENABLED` defaults to `true` in every environment, including production.
Enabled deployments support GitHub, Google, Facebook, and Twitter and require their
configured provider credentials. Set `SOCIAL_OAUTH_ENABLED=false` explicitly for a
deployment without social sign-in, such as the AWS PoC. The disabled factories do not
resolve provider credentials and return empty provider and provider-name collections;
social sign-in endpoints return `unsupported_provider`. Set the flag back to `true`
with valid provider credentials to re-enable social sign-in without a source change.
Local registration, password sign-in, and token flows remain unchanged.

#### JWT

- `JWT_TOKEN_TTL`: The TTL for JWT tokens in seconds.

#### Security and Tokens

- `JWT_ISSUER`: Expected JWT issuer for first-party access tokens (default: `vilnacrm-user-service`).
- `JWT_AUDIENCE`: Expected JWT audience for first-party access tokens (default: `vilnacrm-api`).
- `AUTH_ACCESS_TOKEN_TTL_SECONDS`: Access token lifetime used by the sign-in flow (default: `900`).
- `AUTH_STANDARD_SESSION_TTL_SECONDS`: Standard session TTL in seconds (default: `900`).
- `AUTH_REMEMBER_ME_SESSION_TTL_SECONDS`: Remember-me session TTL in seconds (default: `2592000`).
- `AUTH_STANDARD_COOKIE_MAX_AGE`: Standard auth cookie max-age in seconds (default: `900`).
- `AUTH_REMEMBER_ME_COOKIE_MAX_AGE`: Remember-me auth cookie max-age in seconds (default: `2592000`).
- `REQUEST_BODY_MAX_SIZE_BYTES`: Maximum accepted request body size in bytes (default: `65536`).
- `USER_BATCH_MAX_SIZE`: Maximum number of users accepted by `POST /api/users/batch` in one request (default: `100`). Must be at least `1`: the application fails to boot (the validator constructor throws `InvalidArgumentException`) when it is below `1`. Larger payloads are rejected with HTTP 422 before any per-entry validation, provided the body is within `REQUEST_BODY_MAX_SIZE_BYTES` (default `65536`); a larger body is rejected earlier with HTTP 413 by the request body size listener, before batch validation runs. The value is published as `maxItems` in the OpenAPI spec. Keep the load-test `endpoints.createUserBatch.batchSize` at or below it.
- `CONFIRMATION_TOKEN_LENGTH`: The length of user confirmation tokens (default: 32).
- `PASSWORD_RESET_TOKEN_LENGTH`: The length of password reset tokens (default: 32).
- `PASSWORD_RESET_TOKEN_EXPIRATION_HOURS`: How long password reset tokens are valid in hours (default: 1).
- `PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS`: Maximum password reset requests allowed within the rate limit interval (default: 1000).
- `PASSWORD_RESET_RATE_LIMIT_INTERVAL`: The time window for password reset rate limiting (default: "1 hour").
- `PASSWORD_RESET_CONFIRM_RATE_LIMIT_MAX_REQUESTS`: Maximum password reset confirmation requests allowed within the rate limit interval (default: 10).
- `PASSWORD_RESET_CONFIRM_RATE_LIMIT_INTERVAL`: The time window for password reset confirmation rate limiting (default: "1 minute").
- `GLOBAL_API_ANONYMOUS_RATE_LIMIT_MAX_REQUESTS`: Maximum anonymous API requests allowed per interval (default: 100).
- `GLOBAL_API_ANONYMOUS_RATE_LIMIT_INTERVAL`: Time window for anonymous API rate limiting (default: "1 minute").
- `GLOBAL_API_AUTHENTICATED_RATE_LIMIT_MAX_REQUESTS`: Maximum authenticated API requests allowed per interval (default: 300).
- `GLOBAL_API_AUTHENTICATED_RATE_LIMIT_INTERVAL`: Time window for authenticated API rate limiting (default: "1 minute").
- `REGISTRATION_RATE_LIMIT_MAX_REQUESTS`: Maximum registration requests allowed per interval (default: 5).
- `REGISTRATION_RATE_LIMIT_INTERVAL`: Time window for registration rate limiting (default: "1 minute").
- `PASSKEY_RP_ID`: WebAuthn relying party id used for passkey registration and authentication.
- `PASSKEY_RP_NAME`: WebAuthn relying party display name.
- `PASSKEY_ALLOWED_ORIGINS`: Comma-separated browser origins allowed for WebAuthn ceremonies.
- `PASSKEY_TIMEOUT_SECONDS`: Browser WebAuthn ceremony timeout in seconds; must be greater than `0` and no more than `600`.
- `PASSKEY_CHALLENGE_TTL_SECONDS`: Server-side passkey challenge TTL in seconds; must be greater than `0` and no more than `600`.
- `make passkey-production-readiness`: Production preflight that updates MongoDB
  indexes and asserts passkey configuration in the production runtime plus the
  unique `passkey_credentials.credential_id` index, the
  `passkey_credentials.user_id` lookup index, the
  `passkey_challenges.{purpose,user_id}` lookup index, and the
  `passkey_challenges.expires_at` TTL index with `expireAfterSeconds=0` before
  passkey traffic is enabled. Required indexes must be full, visible,
  non-sparse, non-partial, default-collation indexes.
- `PASSKEY_PRODUCTION_TRAFFIC_ENABLED`: Production-only release flag for
  passkey REST and GraphQL traffic. Keep `false` until production monitoring
  and alerts are ready. The Docker Compose production services pass this value
  through from the deployment environment.
- `PASSKEY_PRODUCTION_MONITORING_READY`: Production-only readiness flag
  confirming passkey latency, traffic, error-rate, active-challenge,
  expired-challenge, and TTL-index monitoring controls exist. The Docker
  Compose production services pass this value through from the deployment
  environment.
- `OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS`: Maximum token exchange requests allowed per interval (default: 10).
- `OAUTH_TOKEN_RATE_LIMIT_INTERVAL`: Time window for token exchange rate limiting (default: "1 minute").
- `SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS`: Maximum sign-in attempts per IP per interval (default: 10).
- `SIGNIN_IP_RATE_LIMIT_INTERVAL`: Time window for sign-in IP rate limiting (default: "1 minute").
- `SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS`: Maximum sign-in attempts per email per interval (default: 5).
- `SIGNIN_EMAIL_RATE_LIMIT_INTERVAL`: Time window for sign-in email rate limiting (default: "1 minute").
- `TWOFA_VERIFICATION_USER_RATE_LIMIT_MAX_REQUESTS`: Maximum 2FA verification attempts per user per interval (default: 5).
- `TWOFA_VERIFICATION_USER_RATE_LIMIT_INTERVAL`: Time window for 2FA verification user rate limiting (default: "1 minute").
- `TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS`: Maximum 2FA verification attempts per IP per interval (default: 5).
- `TWOFA_VERIFICATION_IP_RATE_LIMIT_INTERVAL`: Time window for 2FA verification IP rate limiting (default: "1 minute").
- `TWOFA_SETUP_RATE_LIMIT_MAX_REQUESTS`: Maximum 2FA setup requests per user per interval (default: 5).
- `TWOFA_SETUP_RATE_LIMIT_INTERVAL`: Time window for 2FA setup rate limiting (default: "1 minute").
- `TWOFA_CONFIRM_RATE_LIMIT_MAX_REQUESTS`: Maximum 2FA confirmation requests per user per interval (default: 5).
- `TWOFA_CONFIRM_RATE_LIMIT_INTERVAL`: Time window for 2FA confirmation rate limiting (default: "1 minute").
- `TWOFA_DISABLE_RATE_LIMIT_MAX_REQUESTS`: Maximum 2FA disable requests per user per interval (default: 3).
- `TWOFA_DISABLE_RATE_LIMIT_INTERVAL`: Time window for 2FA disable rate limiting (default: "1 minute").
- `EMAIL_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS`: Maximum email confirmation requests per interval (default: 10).
- `EMAIL_CONFIRMATION_RATE_LIMIT_INTERVAL`: Time window for email confirmation rate limiting (default: "1 minute").
- `USER_COLLECTION_RATE_LIMIT_MAX_REQUESTS`: Maximum user collection requests per interval (default: 30).
- `USER_COLLECTION_RATE_LIMIT_INTERVAL`: Time window for user collection rate limiting (default: "1 minute").
- `USER_UPDATE_RATE_LIMIT_MAX_REQUESTS`: Maximum user update requests per user per interval (default: 10).
- `USER_UPDATE_RATE_LIMIT_INTERVAL`: Time window for user update rate limiting (default: "1 minute").
- `USER_DELETE_RATE_LIMIT_MAX_REQUESTS`: Maximum user delete requests per user per interval (default: 3).
- `USER_DELETE_RATE_LIMIT_INTERVAL`: Time window for user delete rate limiting (default: "1 minute").
- `USER_AVATAR_RATE_LIMIT_MAX_REQUESTS`: Maximum profile photo uploads/removals per user per interval, REST and GraphQL (default: 5).
- `USER_AVATAR_RATE_LIMIT_INTERVAL`: Time window for profile photo rate limiting (default: "1 minute").
- `RESEND_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS`: Maximum resend confirmation requests per interval (default: 3).
- `RESEND_CONFIRMATION_RATE_LIMIT_INTERVAL`: Time window for resend confirmation rate limiting (default: "1 minute").
- `RESEND_CONFIRMATION_TARGET_RATE_LIMIT_MAX_REQUESTS`: Maximum resend confirmation requests per target user per interval (default: 3).
- `RESEND_CONFIRMATION_TARGET_RATE_LIMIT_INTERVAL`: Time window for resend confirmation target-user rate limiting (default: "1 minute").
- `RECOVERY_CODES_RATE_LIMIT_MAX_REQUESTS`: Maximum recovery code regeneration requests per user per interval (default: 3).
- `RECOVERY_CODES_RATE_LIMIT_INTERVAL`: Time window for recovery code regeneration rate limiting (default: "1 minute").
- `SIGNOUT_RATE_LIMIT_MAX_REQUESTS`: Maximum sign-out requests per user per interval (default: 10).
- `SIGNOUT_RATE_LIMIT_INTERVAL`: Time window for sign-out rate limiting (default: "1 minute").
- `SIGNOUT_ALL_RATE_LIMIT_MAX_REQUESTS`: Maximum sign-out-all requests per user per interval (default: 5).
- `SIGNOUT_ALL_RATE_LIMIT_INTERVAL`: Time window for sign-out-all rate limiting (default: "1 minute").

#### Profile photos (avatars)

See [User profile photo](user-avatars.md) for the S3 storage, CDN, bucket policy and CSP details.

- `AVATAR_STORAGE_DRIVER`: Avatar storage adapter, `s3` or `local` (default: `s3`; `local` in dev, test and load_test). Any other value fails on first use.
- `AVATAR_S3_BUCKET`: Bucket of the `s3` driver (empty by default; required by the `s3` driver, an empty value fails on first use).
- `AVATAR_S3_REGION`: Region of the bucket (default: `eu-central-1`).
- `AVATAR_S3_ENDPOINT`: Endpoint of an S3-compatible store; empty means AWS (default: empty).
- `AVATAR_S3_USE_PATH_STYLE`: Use path-style addressing, needed by some S3-compatible stores (default: `false`).
- `AVATAR_S3_PREFIX`: Optional object key prefix such as `avatars/`; it is part of the public URL (default: `avatars/`).
- `AVATAR_STORAGE_PATH`: Directory of the `local` driver, for development and tests (default: `/srv/app/var/avatars`).
- `AVATAR_PUBLIC_BASE_URL`: Public origin used to build `User.avatarUrl`: the CDN in front of the bucket in production (placeholder: `https://cdn.example.com`; `https://localhost/api/avatars` in dev and test). Clients with a strict CSP must allow it in `img-src`.

S3 credentials are not configured here: the AWS SDK default provider chain resolves them (IRSA or pod identity, or `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY` from a Secret).

- `AVATAR_MAX_BYTES`: Largest accepted upload in bytes (default: 2097152).
- `AVATAR_MAX_DIMENSION`: Largest accepted width or height in pixels (default: 4096).
- `AVATAR_MAX_PIXELS`: Largest accepted total pixel count, width times height (default: 16000000); checked before the image is decoded.

#### CORS

- `CORS_ALLOW_ORIGIN`: The regular expression defining the allowed origins for Cross-Origin Resource Sharing (CORS).

Allowed request headers are set in `config/packages/nelmio_cors.yaml`: `Content-Type`, `Authorization`, `X-Request-Id` and `X-Correlation-Id`. The two correlation headers are sent by the CRM frontend on every request; they are an interim allowance until the API gateway answers CORS preflights (VilnaCRM-Org/api-gateway-service#11).

#### Development

- `STRUCTURIZR_PORT`: The port on which Structurizr architecture diagrams are served.
- `XDEBUG_MODE`: Xdebug mode configuration (e.g., `off`, `debug`, `coverage`).

Learn more about [Symfony Environment Variables](https://symfony.com/doc/current/configuration.html#configuring-environment-variables-in-env-files)

### Managing different environments

You can use `.env.test` and `.env.prod` to override variables for other environments.

- **`.env.test`**: Contains environment variables for the testing environment. Use this file to set configurations that should only apply when running tests, such as database connections, API endpoints, and service credentials that are different from your production settings.

- **`.env.prod`**: Holds environment variables for the production environment. This file should include configurations for your live application, such as database URLs, third-party API keys, and any other variables that your application needs to run in production.

#### Best Practices

1. Never commit your `.env.prod` file to version control. This file will likely contain sensitive information that should not be exposed publicly.

2. While your `.env.prod` file should not be committed to version control, your `.env.test` file can be if it does not contain sensitive information. This helps maintain consistency across testing environments.

## Configuring Load Tests

The User Service includes a comprehensive suite for load testing its endpoints. The configuration for these tests is defined in a JSON file (`tests/Load/config.json.dist`). Below is a guide on how to configure general settings and specific endpoint settings for load testing.

### General Settings

First of all, there are settings common for each testing script. Here is their breakdown:

- `apiHost`: Specifies the hostname for the API to make requests to.
- `apiPort`: Specifies the post for the API to be added to a host.
- `mailCatcherPort`: Specifies the port number for MailCatcher, to retrieve confirmation tokens.
- `batchSize`: Specifies the batch size, used for inserted users before script execution.
- `delayBetweenScenarios`: Specifies the delay (in seconds) between scenarios execution.
- `usersFileName`: Specifies the name of a `.json`, which contains the data of inserted users.
- `usersFileLocation`: Specifies the location of a `.json` file with users, relative to a `/tests/Load` folder.

### Endpoint Settings

Each endpoint testing config has some common settings. Here is their breakdown:

- `setupTimeoutInMinutes`: Specifies the time (in minutes) for setting up the load testing environment for each script before it will be executed.
- `teardownTimeoutInMinutes`: Specifies the time (in minutes) finishing the load test script after execution.

- `smoke`: Configuration for smoke testing.

  - `threshold`: Specifies the threshold for response time (in milliseconds).
  - `rps`: Specifies the requests per second (RPS) for the smoke test.
  - `vus`: Specifies the virtual users (VUs) for the smoke test.
  - `duration`: Specifies the duration of the smoke test (in seconds).

- `average`: Configuration for average load testing.

  - `threshold`: Specifies the threshold for response time (in milliseconds).
  - `rps`: Specifies the requests per second (RPS) for average load testing.
  - `vus`: Specifies the virtual users (VUs) for average load testing.
  - `duration`: Specifies the duration of each phase of the load test:
    - `rise`: The duration of the ramp-up phase (in seconds).
    - `plateau`: The duration of the plateau phase (in seconds).
    - `fall`: The duration of the ramp-down phase (in seconds).

- `stress`: Configuration for stress testing.

  - `threshold`: Specifies the threshold for response time (in milliseconds).
  - `rps`: Specifies the requests per second (RPS) for stress testing.
  - `vus`: Specifies the virtual users (VUs) for stress testing.
  - `duration`: Specifies the duration of each phase of the load test:
    - `rise`: The duration of the ramp-up phase (in seconds).
    - `plateau`: The duration of the plateau phase (in seconds).
    - `fall`: The duration of the ramp-down phase (in seconds).

- `spike`: Configuration for spike testing.
  - `threshold`: Specifies the threshold for response time (in milliseconds).
  - `rps`: Specifies the requests per second (RPS) for spike testing.
  - `vus`: Specifies the virtual users (VUs) for spike testing.
  - `duration`: Specifies the duration of each phase of the spike test:
    - `rise`: The duration of the spike ramp-up phase (in seconds).
    - `fall`: The duration of the spike ramp-down phase (in seconds).

Learn more about [Load testing with K6](https://grafana.com/docs/k6/latest/javascript-api/k6/)

### OAuth Endpoint settings

OAuth testing authentication endpoint requires additional settings, such as OAuth Client credentials. Here is their breakdown:

- `clientName`: Specifies the name of the OAuth client.
- `clientSecret`: Specifies the secret key used for authentication by the OAuth client.
- `clientID`: Specifies the client identifier assigned by the authorization server.
- `clientRedirectUri`: Specifies the URI to which the authorization server will redirect the user after authorization.

### Collection testing settings

Testing of endpoints that return collection requires additional settings, such as a number of users to get with each request:

- `usersToGetInOneRequest`: Amount of users to retrieve with each request.

### Create user batch settings

User batch endpoint testing requires additional settings, such as the size of the user's batch to be sent with each request:

- `batchSize`: Specifies the batch size, used for each request. It must not exceed `USER_BATCH_MAX_SIZE` (default: `100`).

Learn more about [OAuth Server Bundle](https://oauth2.thephpleague.com/).

Learn more about [Community and Support](community-and-support.md).

### SQS credentials in AWS

Production SQS health checks use the AWS SDK default credential provider chain
and the regional AWS endpoint. ECS deployments must attach a task role with
`sqs:GetQueueUrl` on the preprovisioned `health-check-queue`. Health checks only
look up this queue; they never create it. LocalStack setup must create it before
running application health checks. The ECS
execution role does not provide application credentials. Do not inject static
AWS access keys or mount shared AWS credential files into the application.

Deploy this configuration in the application image before removing the legacy
health-check IAM user and access key from an existing infrastructure stack.
Development and test environments retain explicit LocalStack endpoint and dummy
credentials. A non-production AWS deployment should run with `APP_ENV=prod`.

See the [AWS SDK credential provider documentation](https://docs.aws.amazon.com/sdk-for-php/v3/developer-guide/defaultprovider-provider.html).

### Production web and worker containers

Build the web image from the `frankenphp_prod` target. Its production Caddy
configuration serves HTTP on port 80 behind the ALB HTTPS listener and forces
`APP_ENV=prod` and `APP_DEBUG=0`. It exposes no test listener. The development
Caddy configuration and its arbitrary listener/configuration overrides do not
apply to this production target.

Build the worker image from the `app_workers` target. Supervisor runs ten
production consumers for `send-email`, `insert-user-batch`, and `domain-events`.
Failed-message transports are not consumed automatically. Worker output goes
to standard output and standard error for collection by the container platform.
The container health check requires all ten expected consumers to be running;
a missing, stopped, or unexpected process makes the check fail. This process
check does not prove message delivery or downstream service availability.

### SES delivery with task credentials

The application includes the Symfony Amazon Mailer SDK transport. Use
`ses+api://default?region=eu-central-1` as the mailer DSN for the TEST PoC, with
the approved sending identity and recipient restrictions on the ECS task role.
Do not put AWS access keys in the DSN. SES sandbox identity and recipient
verification still apply; installing the transport does not configure or
verify those identities.
