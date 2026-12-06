# Architecture: user-service on Kubernetes with Doctrine ORM on PostgreSQL

Bundle: `specs/573-k8s-migration-e14-e33/` · Predecessors: `research.md`, `product-brief.md`, `prd.md` ·
Org architecture and ADRs: `specs/issue-307-k8s-native-platform/architecture.md` in
VilnaCRM-Org/bootstrap-infrastructure#311 (ADR-4 is the Pooler decision). Repo ADRs are prefixed
`US-ADR-`. Bounded contexts and layers (Domain, Application, Infrastructure, Deptrac) do not change.

## 1. Current and target at a glance

```text
CURRENT (AWS)                                   TARGET (Kubernetes, in the cluster)
-------------------------------------------     -------------------------------------------------
client -> API Gateway/ALB -> FrankenPHP         client -> gateway (route file) -> Rollout (canary)
  Doctrine ODM  -> MongoDB / DocumentDB            Doctrine ORM -> PgBouncer (CNPG Pooler, txn mode)
  Messenger     -> SQS (+ LocalStack in dev)                      -> PostgreSQL 19 database `users`
  EMF           -> CloudWatch (via stdout)         Messenger     -> shared Kafka transport (+ outbox)
  Symfony Mailer-> SES API (ECS task role)         Prometheus    -> /metrics (management port) -> VM
  cache/lockout/OAuth state/limiter -> Redis       SMTP (SES over 587, Secret) via MAILER_DSN
  supervisord, 10 consumers in one container       Valkey (standalone, ACL user) -- no code change
  image runs as root, generates keys, bakes .env   workers x3 + outbox relay; PreSync migrate Job
  ECR (OIDC publish workflow)                      non-root read-only image; keys from SealedSecret
                                                   GHCR digest, cosign, deploy/prod promotion
```

Request path in the target: caller (crm or website, flag `user-service.k8s-exposure`) -> gateway route
`deploy/routes/user-service.json` -> `user-service` Service -> Rollout pods (FrankenPHP worker mode, 2 in
prod, 1 in test). Pods reach PgBouncer (`rw` Pooler), Valkey, Kafka, the relay proxy (flags), SMTP, and
OAuth provider hosts on 443; nothing else (default-deny NetworkPolicy with positive egress tests).

## 2. Component view (what changes where)

| Layer                 | Component                                                                                                                      | Change                                                                                            | Story               |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- | ------------------- |
| Domain                | entities `User`, `AuthSession`, `AuthRefreshToken`, `PasswordResetToken`, `PendingTwoFactor`, `RecoveryCode`, `SocialIdentity` | unchanged API; docblocks about ODM updated; no attributes added                                   | S33.3               |
| Domain                | repository interfaces (7)                                                                                                      | unchanged signatures                                                                              | S33.4               |
| Application           | handlers, subscribers, processors, providers                                                                                   | idempotency declaration added; `UserCollectionProvider` unchanged                                 | S14.2               |
| Infrastructure        | `MongoDB*Repository` x7                                                                                                        | replaced by `Doctrine*Repository` (the `MongoDB` prefix becomes `Doctrine`; names fixed in S33.4) | S33.4               |
| Infrastructure        | `MongoDBWriteResultCounter`                                                                                                    | deleted; affected-row count comes from DBAL                                                       | S33.8               |
| Infrastructure        | five DoctrineTypes                                                                                                             | rewritten as DBAL types                                                                           | S33.5               |
| Infrastructure        | five League adapters                                                                                                           | ported                                                                                            | S33.5               |
| Infrastructure        | Backfill command trio                                                                                                          | deleted (legacy repair), see `US-ADR-4`                                                           | S33.10              |
| Shared Infrastructure | EMF observability (53 files)                                                                                                   | replaced by Prometheus adapter; EMF removed                                                       | S14.4               |
| Shared Infrastructure | `ResilientAsyncEventDispatcher`, `DomainEventMessageHandler`, `DomainEventEnvelope`                                            | outbox write plus relay; idempotent consumer                                                      | S14.2, S14.3        |
| Internal              | `DBCheckSubscriber`, `BrokerCheckSubscriber`                                                                                   | `SELECT 1`; Kafka metadata                                                                        | S14.4               |
| Config                | `doctrine_mongodb.yaml`                                                                                                        | replaced by `doctrine.yaml` and `doctrine_migrations.yaml`                                        | S33.3               |
| Config                | `messenger.yaml`, `services.yaml`, `league_oauth2_server.yaml`                                                                 | new transports, aliases, adapter wiring                                                           | S14.3, S33.4        |
| Ops                   | `Dockerfile`, compose files, `Makefile`, workflows, `infrastructure/**`                                                        | per stories                                                                                       | S14.1, S14.7, S14.9 |
| Deploy                | `deploy/**`                                                                                                                    | new                                                                                               | S14.6 to S14.8      |

## 3. Relational schema (E33 design input, confirmed in S33.2)

Database `users` in the `pg` cluster, schema `public`, login `users` (per-service, NFR-15). Table and
column names are snake_case in the database; entity property names do not change. Timestamps are
`timestamptz` with microsecond precision (ODM stored millisecond UTC dates; the export tool truncates
to the millisecond and the verifier compares at millisecond precision).

| Table (from)                                           | Primary key              | Columns and types                                                                                                                                                                                                                     | Indexes and constraints                                                                                                                                                                                   |
| ------------------------------------------------------ | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `users` (User)                                         | `id uuid`                | `email varchar(255)`, `normalized_email varchar(255) NOT NULL`, `initials varchar(255)`, `password varchar(255)`, `confirmed bool`, `two_factor_enabled bool`, `two_factor_secret text NULL`, `last_accepted_totp_timestep int8 NULL` | unique partial `uniq_users_normalized_email (normalized_email) WHERE normalized_email <> ''`; `idx_users_email (email)`; `idx_users_initials_id (initials, id)`; `idx_users_confirmed_id (confirmed, id)` |
| `auth_sessions`                                        | `id varchar(64)`         | `user_id varchar(255)`, `ip_address varchar(64)`, `user_agent text`, `created_at`, `expires_at`, `revoked_at NULL`, `remember_me bool`                                                                                                | `(user_id, revoked_at)`, `(expires_at)`, `(revoked_at)`                                                                                                                                                   |
| `auth_refresh_tokens`                                  | `id varchar(64)`         | `session_id varchar(64)`, `token_hash char(64)`, `rotated_at NULL`, `grace_used bool`, `revoked_at NULL`, `expires_at`                                                                                                                | unique `(token_hash)`; `(session_id, revoked_at)`; `(expires_at)`                                                                                                                                         |
| `password_reset_tokens`                                | `token_value char(64)`   | `user_id varchar(255)`, `expires_at`, `created_at`, `is_used bool`                                                                                                                                                                    | `(user_id)`, `(expires_at)`, `(created_at)`, `(user_id, is_used, expires_at)`                                                                                                                             |
| `pending_two_factor`                                   | `id varchar(64)`         | `user_id varchar(255)`, `created_at`, `expires_at`, `remember_me bool`, `failed_attempts int4`                                                                                                                                        | `(user_id)`, `(expires_at)` (for the cleanup scan)                                                                                                                                                        |
| `recovery_codes`                                       | `id varchar(64)`         | `user_id varchar(255)`, `code_hash text`, `used_at NULL`                                                                                                                                                                              | `(user_id, used_at)`, `(used_at)`                                                                                                                                                                         |
| `social_identities`                                    | `id varchar(64)`         | `provider varchar(32)`, `provider_id varchar(255)`, `user_id varchar(255)`, `created_at`, `last_used_at`                                                                                                                              | unique `(provider, provider_id)`; unique `(user_id, provider)`; `(user_id)` (redundant with the unique pair prefix; dropped if S33.2 review agrees)                                                       |
| `oauth2_clients` (Client, superclass fields flattened) | `identifier varchar(32)` | `name`, `secret NULL`, `redirect_uris jsonb NULL`, `grants jsonb NULL`, `scopes jsonb NULL`, `active bool`, `allow_plain_text_pkce bool`                                                                                              | `(active)`                                                                                                                                                                                                |
| `oauth2_access_tokens`                                 | `identifier varchar(80)` | `expiry`, `user_identifier varchar(255) NULL`, `revoked bool`, `scopes jsonb NULL`, `client varchar(32) NOT NULL`                                                                                                                     | FK `client -> oauth2_clients(identifier) ON DELETE CASCADE`; `(expiry)`, `(user_identifier)`, `(client)`                                                                                                  |
| `oauth2_authorization_codes`                           | `identifier varchar(80)` | same shape as access tokens                                                                                                                                                                                                           | same FK and indexes                                                                                                                                                                                       |
| `oauth2_refresh_tokens`                                | `identifier varchar(80)` | `expiry`, `revoked bool`, `access_token varchar(80) NULL`                                                                                                                                                                             | FK `access_token -> oauth2_access_tokens(identifier) ON DELETE SET NULL`; `(expiry)`, `(access_token)`                                                                                                    |

Plus migration-owned tables: `doctrine_migration_versions`, the outbox table `outbox_messages`, the
idempotency table `processed_messages` (shapes defined by the php-service-template package in E13;
S14.3 only wires them).

Column widths are initial values; S33.2 confirms them against factories, fixtures and the A1 inventory
(for example `user_id` must accept service-principal subjects used by integration tests, which are not
UUIDs, so it stays `varchar`). No customer-tenant key exists on any table (US-NFR-13).

### 3.1 Type mapping

| ODM type                                              | ORM type                                                          | Notes                                                                                                                                       |
| ----------------------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `domain_uuid`                                         | `domain_uuid` DBAL type, SQL declaration `UUID` (platform `guid`) | `convertToPHPValue` returns `Uuid`; malformed input throws and the repository maps lookups by an invalid id to "not found", pinned in S33.1 |
| `oauth2_scope`, `oauth2_grant`, `oauth2_redirect_uri` | DBAL types over `jsonb` (list of strings)                         | `ClientManager::list` filters use `jsonb @>` through a native query (the DQL has no containment operator); tables are tiny, no GIN index    |
| `oauth_provider`                                      | DBAL type over `varchar(32)`                                      |                                                                                                                                             |
| `string`, `boolean`, `int`                            | `string`, `boolean`, `integer`/`bigint`                           | `last_accepted_totp_timestep` is `bigint` (TOTP time step fits int4 until 2106; bigint kept for parity with ODM int64)                      |
| `date_immutable`, `date`                              | `datetimetz_immutable`                                            | League `expiry` accepts any `DateTimeInterface`                                                                                             |
| `reference-one store-as=id`                           | `ManyToOne` with join column (FK)                                 | cascade rules above                                                                                                                         |

## 4. Architecture decision records

### US-ADR-1 XML ORM mappings, Domain stays framework-free

Decision: add `doctrine/doctrine-bundle` and `doctrine/doctrine-migrations-bundle`; map entities with XML
files `config/doctrine/{User,OAuth/Domain,OAuth/League}/*.orm.xml`; keep Domain classes annotation-free;
map the four vendor League models (and the superclass) with our own XML like today. `api_platform.doctrine`
stays `false`. Why: the repository rule is "XML mappings, Domain annotation-free" and Deptrac Domain may
depend only on `PhpAttributes`. Consequence: `doctrine.yaml` lists the three mapping roots and the five
custom types. Alternative rejected: attributes on entities (breaks layer rule).

### US-ADR-2 Identifier, time, array and reference choices

Decision: see section 3. `users.id` is native `uuid`; other identifiers stay strings because factories and
test fixtures create ULIDs and non-UUID subjects. No foreign keys between User-context tables (parity with
ODM, no cross-table lock behaviour change, deletion order stays in the command handlers); within OAuth, the
two references become foreign keys with `CASCADE` (client to tokens and codes) and `SET NULL` (access token
to refresh token), which replaces `unlinkRefreshTokens` and removes today's orphan tokens. This is a
behaviour decision, not a port: S33.1 first observes on ODM what a token of a removed client does today
(B19, T33.1.8). If it still validates today, the cascade is a deliberate security-tightening change and an
explicit exception to US-NFR-2 that a maintainer approves (OQ-7) before S33.5; the pinning test then asserts
the old outcome on ODM and the new outcome on ORM in two named, reviewed cases, and is never edited
silently. If maintainers decline, the FK is created without `ON DELETE CASCADE` (`NO ACTION` would block
`remove`, so the adapter deletes the client's tokens explicitly only when that matches B19, otherwise the
column stays without FK). Alternatives rejected:
`citext` for e-mail (the repository already normalizes; no extension needed), PostgreSQL arrays for scopes
(League models hydrate lists of value objects; jsonb keeps the round trip trivial).

### US-ADR-3 Guards are atomic conditional writes, no version column

Decision: each guard in research 3.5 becomes one statement whose affected-row count is the result:

```sql
UPDATE auth_refresh_tokens SET rotated_at = :t
 WHERE token_hash = :h AND rotated_at IS NULL AND revoked_at IS NULL AND expires_at > :t;   -- rows = 1 wins
UPDATE auth_refresh_tokens SET grace_used = true
 WHERE token_hash = :h AND rotated_at >= :w AND grace_used = false AND revoked_at IS NULL AND expires_at > :now;
UPDATE recovery_codes SET used_at = :t WHERE id = :id AND used_at IS NULL;
DELETE FROM pending_two_factor WHERE id = :id AND expires_at >= :now;                       -- rows = 1 consumed
```

They run through DBAL (`Connection::executeStatement`) or DQL bulk statements, never through a read then
`flush()`, so PostgreSQL's row lock serializes two writers and the loser sees zero rows (READ COMMITTED
re-checks the predicate after the winner commits). Identity-map handling copies today's code per method
(research 3.5, appendix A B24 and B25): the bulk writes `revokeBySessionId`, `revokeOtherActiveByUserId` and
`deleteByUserId` clear the entity class when rows changed; `markAsUsedIfUnused` updates the managed
`RecoveryCode` (if loaded) after a winning update; `markAsRotatedIfActive`, `markGraceUsedIfEligible` and
`consumeIfActive` touch the identity map not at all. Pinned by tests. The org text
"`WHERE version = ?`" is read as "`WHERE <guard>`"; a version column is added only if S21.3 shows a guard
that cannot be expressed as a predicate. Alternatives rejected: ORM optimistic locking (`@Version`) because
it adds a column and a read-modify-write round trip the code does not do today; `SELECT ... FOR UPDATE`
(transaction-scoped lock, works with the Pooler but needlessly widens the critical section).

### US-ADR-4 Partial unique index; legacy e-mail repair is not ported

Decision: `CREATE UNIQUE INDEX uniq_users_normalized_email ON users (normalized_email) WHERE
normalized_email <> ''`, declared in the XML mapping with `options where` so schema validation stays
clean. `DuplicateEmailException` is raised from `Doctrine\DBAL\Exception\UniqueConstraintViolationException`
by matching the constraint name, not the message text. The `$expr/$toLower/$trim` legacy branch of
`MongoDBUserRepository` and the `app:backfill-user-normalized-emails` command are not ported: a new
database starts clean (A1-true), and the export tool (US-ADR-14) computes `normalized_email` for every
exported row and reports collisions instead of inserting them. Why: porting a repair path for a state that
cannot exist in PostgreSQL adds code that needs 100 percent coverage and MSI. Risk: A1-false data with
case-colliding e-mails; mitigated by the verifier report and a human decision before import.

### US-ADR-5 Pending-2FA expiry by a cleanup command and CronJob

Decision: PostgreSQL stays the store; `consumeIfActive` keeps its `expires_at >= now` predicate (so
correctness never depends on cleanup); a Symfony command `app:cleanup-expired-pending-two-factor` deletes
rows with `expires_at < now() - interval '1 hour'` in bounded batches and is run by a CronJob every five
minutes from the chart (`deploy/chart/templates/cronjob-cleanup.yaml`, helm-unittest). Alternative: Valkey
key with a TTL and `GETDEL`/`HINCRBY`; rejected as default because it adds a second store for a security
state and Valkey loss would silently drop pending sign-ins; S21.2 may flip the decision with evidence.
Command placement follows `code-organization`: `src/User/Infrastructure/Command/`.

### US-ADR-6 Port the five League adapters one to one

Decision: keep `persistence.custom` with the five adapters, reimplemented on `EntityManagerInterface` and
DQL/DBAL, preserving each behaviour in research 3.4. The bundle's own Doctrine persistence
(`persistence.doctrine`) is not adopted in this move because its table and column names, token
persistence rules and revocation semantics would be a second behaviour change inside the same release;
it can be evaluated later to delete code. Consequence: the pinning suite of S33.1 is written against the
adapter interfaces (`ClientManagerInterface` etc.) so it runs unchanged on both implementations.

### US-ADR-7 Pooler safety rules

Decision: runtime traffic uses the Pooler (`rw`, transaction mode); the PreSync migration Job and the
export/verifier tools use the direct read-write service when the migration tooling takes session-level
locks (to be confirmed by S21.5; if the migrator is lock-free the Pooler is used everywhere). Code rules,
enforced by a static check (`make pg-pooler-check`): no `SET`/`RESET`, no `pg_advisory_*`, no `LISTEN`,
no `PREPARE`/`DEALLOCATE` by hand, no `DECLARE CURSOR`, no `WITH HOLD`, no temp tables, no session-scoped
`search_path` changes; transactions are short and always committed or rolled back before the request ends.
DBAL options: `driver pdo_pgsql`, `serverVersion 19`, `charset utf8`, `connect_timeout`, statement timeout
set through the login role default (`ALTER ROLE users SET statement_timeout`) rather than a per-session
`SET`, because a session `SET` is lost across pooled connections.

### US-ADR-8 EntityManager lifecycle in workers and consumers

Decision: FrankenPHP worker mode and Messenger consumers keep PHP state across requests and messages, so:
(a) rely on `kernel.reset` (the Doctrine bundle's `services_resetter`) to clear the manager each request,
verified by the memory tests; (b) after any exception from `flush()` the repository calls
`ManagerRegistry::resetManager()` because a failed flush closes the manager; (c) enable the Doctrine
Messenger middlewares `doctrine_ping_connection`, `doctrine_close_connection`, `doctrine_transaction` on
the consumer bus; (d) batch inserts (`USER_INSERT_BATCH_SIZE`) use `flush()` plus `clear()` per batch inside
a single transaction per batch. Pinned by the repository integration tests and `make memory-tests`.

### US-ADR-9 Messaging: shared Kafka transport, outbox, idempotency

Mapping of today's transports to topics (names follow `<producer-context>.<stream>.v<major>` and the
`user.` prefix enforced by `kafka-provision`):

| Today                 | Target topic and consumer group                                                                                 | Notes                                                                                                |
| --------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `domain-events`       | `user.events.v1` (key = aggregate id, normally user id), retry `user.events.v1.retry`, DLQ `user.events.v1.dlq` | produced through the outbox relay, consumed by user-service workers (subscribers) and by the gateway |
| `send-email`          | `user.mail.v1`, retry and DLQ                                                                                   | internal only; key = recipient user id                                                               |
| `insert-user-batch`   | `user.registrations.v1`, retry and DLQ                                                                          | internal; key = new user id (prevents interleaving per user)                                         |
| `failed-*` transports | replaced by the DLQ topics                                                                                      | replay by a documented command, not auto-consumed                                                    |

Outbox: the domain events recorded by an aggregate are inserted into `outbox_messages` inside the same
transaction as the aggregate write (this replaces the never-throws dispatch of `ResilientAsyncEventDispatcher`
and its `SqsDispatchFailureMetric`); a relay worker publishes and marks rows, exactly once to the outbox and
at least once to Kafka. Idempotency: the E13 middleware records `(consumer, message id)` in
`processed_messages` inside the handler's transaction; subscribers with non-transactional effects (e-mail)
use a deterministic message id per event and subscriber, so a redelivered `domain-events` message does not
send a second mail. `DomainEventMessageHandler`'s "log, emit metric, acknowledge" policy is kept only for
best-effort subscribers (metrics, cache invalidation) and replaced by "fail so it is retried then
dead-lettered" for the e-mail and token subscribers (decision per subscriber in S14.2, recorded in a table).

### US-ADR-10 Metrics and logs

Decision: Prometheus text exposition at `/metrics` on a management listener (port 9090 in the pod, not in
the gateway route set, scraped by the chart `ServiceMonitor`). The EMF metrics map as:

| EMF class                                                                    | Prometheus metric (counter unless noted)                                                        | Labels (bounded)                   |
| ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ---------------------------------- |
| `EndpointInvocationsMetric`                                                  | `user_service_endpoint_invocations_total`                                                       | `endpoint`, `operation`            |
| `EndpointOperationBusinessMetric`                                            | `user_service_endpoint_operations_total`                                                        | `endpoint`, `operation`, `outcome` |
| `UsersRegisteredMetric`, `UsersUpdatedMetric`, `PasswordResetRequestsMetric` | `user_service_users_registered_total`, `..._updated_total`, `..._password_reset_requests_total` | none                               |
| `EventSubscriberFailureMetric`                                               | `user_service_event_subscriber_failures_total`                                                  | `subscriber`, `event`              |
| `SqsDispatchFailureMetric`                                                   | `user_service_outbox_publish_failures_total`                                                    | `event`                            |

Storage: `promphp/prometheus_client_php` with the APCu adapter for web pods (APCu is already installed);
worker pods run CLI where APCu is per process, so the consumers expose metrics through the Valkey adapter
or, if the S14.4 spike task finds that costly, OTLP to VictoriaMetrics (fallback allowed by FR-58). Labels
never contain user id, e-mail or token. Logs: Monolog JSON formatter on stdout at `info`, a processor adds
`trace_id` from the `traceparent` header and scrubs PII keys (`email`, `password`, `token`, `code`,
`secret`, `authorization`); this implements #471 for the paths the migration touches.

### US-ADR-11 Mail by SMTP

Decision: `MAILER_DSN=smtp://<user>:<pass>@email-smtp.<region>.amazonaws.com:587` supplied by a SealedSecret
in test and prod, `smtp://mailer:1025` locally; `symfony/amazon-mailer` is removed. The egress policy allows
587 only for pods labelled `vilna.io/egress=external` (FR-29). Mail sending stays in the `user.mail.v1`
consumer (decoupled from request latency).

### US-ADR-12 Flags

Decision: `open-feature/sdk` with the provider recorded by S28.5 (default assumption: the OFREP provider
pointed at the in-cluster relay). One `FlagEvaluatorInterface` in `src/Shared/Application/` with a
Infrastructure adapter; evaluation has a 200 ms timeout, a per-request memo, never throws, and returns the
code default (off) on any failure; flag keys are constants. `deploy/flags/test.yaml` and `prod.yaml` define
`user-service.k8s-exposure` (caller side, so the PHP code only needs it for server-side rollout of new
behaviour; evaluated by crm and website) and any future server-side flags with default off. The
`flags-lint` target is the same script the platform requires (schema, default off, no removal while
referenced).

### US-ADR-13 Chart, workers, jobs, probes

Decision: `deploy/chart/templates/` contains only `{{ include "vilna-service.all" . }}` plus extras:
three worker Deployments (`worker-mail`, `worker-registrations`, `worker-events`) each running
`php bin/console messenger:consume <transport> --time-limit=3600 --memory-limit=...` with a liveness
exec command that checks the consumer heartbeat file and not downstream services; the outbox relay as a
fourth worker (`worker-outbox`); a PreSync Job `migrate` (`php bin/console doctrine:migrations:migrate
--no-interaction --all-or-nothing`); a cleanup CronJob; startup and liveness probe `/healthz`, readiness
`/api/health`; `preStop` sleep and a grace period longer than drain; resources sized from the P2 capacity
data; `values.schema.json` makes missing keys fail the render. Worker replicas are fixed (no HPA) because
Kafka partitions bound consumer scaling; the web Rollout uses HPA bounds inside the fixed nodes.

### US-ADR-14 Data move tooling (A1-false)

Decision: the export tool is a Symfony command (`app:export-legacy-store`) that reads a MongoDB-compatible
source through a thin read-only adapter and writes into PostgreSQL through the new ORM mapping, so type
conversion, normalization (`normalized_email`) and constraints are the production ones; the dual-read
verifier (`app:verify-legacy-store`) reads every record from both stores and compares counts, per-record
canonical JSON hashes and a table-level checksum, at millisecond precision for dates. Isolation from the
runtime (corrected by the independent review, IR-U01, because Composer has no named dependency groups and
the S33.10 gates would otherwise fail on the tooling): `mongodb/mongodb` is declared in `require-dev` only,
`ext-mongodb` is installed only in a dedicated `legacy_migration` image stage (built from the dev stage,
never promoted) and in the dev/test stage; the two commands and `LegacyStoreReader` are registered only in
a dedicated Symfony environment `legacy` (`config/services_legacy.yaml`, excluded from the default resource
scan) so the prod container never compiles a service that needs the driver. The S33.10 gates are scoped
accordingly: the composer gate checks `require` and the lock's non-dev packages, the image test checks the
`frankenphp_prod` and worker stages, and `no-odm-check` carries an explicit allow-list of exactly these
three files. The commands are tested against a fixture MongoDB container that exists only in the rehearsal
compose profile. Once A1 is recorded true, or the rehearsal and move are complete, the three files, the
stage and the dev dependency are deleted.

### US-ADR-15 Test architecture on PostgreSQL

Decision: compose service `database` becomes `postgres:19` (pinned by digest in CI) with a test database
reset by `make setup-test-db` that drops and recreates the schema from migrations (`doctrine:migrations:migrate`)
so tests exercise the migrations themselves, then `app:seed-test-oauth-client`. Unit tests keep mocking
`EntityManagerInterface`/DBAL connections as today they mock `DocumentManager`; behavioural proof for the
SQL lives in integration tests (repository, adapter, guard, constraint, Pooler). Behat `EnvironmentKernel`
swaps the database URL instead of the MongoDB connection definition. Memory tests reset the new service ids.

## 5. Deployment architecture and dependency map

```text
S21.1 -> S21.2, S21.3 -> S21.5            (P0; S28.2 independent)
S33.1 -> S33.2 -> S33.3 -> S33.4 -> S33.5 ... S33.10 -> S14.9
                    \-> S33.6, S33.7 ----/        S33.8, S33.9 -> S33.10
S33.4 -> S33.11 -> S33.12 (A1-false) -> S14.11
S13.1 -> S14.1 -> S14.6, S14.7 -> S14.8 (needs S33.3), S14.10, S14.12 -> S14.13 (needs S14.9)
S13.3 -> S14.2 -> S14.3 -> S14.5
repo-level extra edges (not in the org file; IR-U03, IR-U04, RF-1):
  S33.3 -> S14.2     idempotency table lives in the migrated schema
  S33.4 -> S14.3     outbox shares the transaction with aggregates already in PostgreSQL
  S14.7 -> S33.7     the CronJob template needs the chart (the command itself can merge first)
  S14.7 -> S33.12    the import Job template needs the chart
S13.5 -> S14.4
```

Phase P3 waves for this repository (from the org sequencing plan): wave 1 S33.1; wave 2 S33.2, S14.1;
wave 3 S33.3, S14.2, S14.4, S14.6, S14.7; wave 4 S33.4, S33.6, S33.7, S14.3, S14.8, S14.10, S14.12;
wave 5 S33.5, S33.8, S33.9, S33.11, S14.5; wave 6 S33.10, S33.12; wave 7 S14.9, S14.11; wave 8 S14.13.
P0 wave: S21.1 (wave 1), S21.2, S21.3, S28.2 (wave 2), S21.5 (wave 4). With the repo-level extra edges,
S14.2 starts once S33.3 is merged (late wave 3), S14.3 slides to wave 5 and S14.5 to wave 6; none of them is
on the critical path (S14.5 finishes on day 26 of the 31-day repository path), so the org wave table needs
no phase change, only the dependency annotations listed in `implementation-readiness.md`.

## 6. Risks and mitigations (repo level)

| ID    | Risk                                                                                                                                                                              | Likelihood / impact | Mitigation                                                                                                   | Story               |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------ | ------------------- |
| R4    | ORM behaviour drift in adapters, guards, types, index, expiry                                                                                                                     | M / H               | pinning tests first; matrix of behaviours; P0 slices                                                         | S33.1, S21.3        |
| R8    | duplicate side effects on redelivery                                                                                                                                              | M / M               | idempotency per handler and subscriber; static check                                                         | S14.2               |
| R36   | export loses or alters records                                                                                                                                                    | M / H               | export through the mapping, dual-read, checksums, rehearsal, old store kept                                  | S33.11, S33.12      |
| R39   | schedule                                                                                                                                                                          | M / M               | S21.6 reconciliation; compose-only tasks first                                                               | all                 |
| US-R1 | closed `EntityManager` after a failed flush in a worker                                                                                                                           | M / H               | reset policy and test                                                                                        | S33.4               |
| US-R2 | 100 percent coverage and MSI make the rewrite of 60 test files the main cost                                                                                                      | H / M               | estimate reconciliation; keep unit tests thin, put SQL proof in integration tests                            | S33.4, S33.5        |
| US-R3 | PgBouncer transaction mode breaks prepared statements or migrator locks                                                                                                           | M / M               | S21.5; direct endpoint for the migration Job                                                                 | S21.5, S33.9        |
| US-R4 | outbox plus idempotency add latency and a new failure mode to registration                                                                                                        | M / M               | load test registration; relay lag alert; rollback by flag                                                    | S14.3, S14.13       |
| US-R5 | key regeneration under A1-false invalidates tokens and 2FA                                                                                                                        | L / H               | fingerprint check; human-only sealing                                                                        | S14.10              |
| US-R6 | `make deptrac --fail-on-uncovered` needs new vendor layers (`Prometheus`, `OpenFeature`, the shared Kafka package) and the `Aws` layer becomes empty; `deptrac.yaml` is protected | M / L               | one maintainer-labelled PR step, batched; stale `phpinsights.php` exempt entries are harmless and left alone | S14.4, S14.5, S14.6 |
| US-R7 | `user.events.v1` leaks PII                                                                                                                                                        | M / H               | field allow-list schema test, OQ-1                                                                           | S14.3               |

## 7. Quality attribute view

Availability: canary, PDB, 2 replicas, expand-only migrations. Consistency: single database transaction for
aggregate plus outbox; guards atomic. Security: unchanged hashing and encryption, keys from Secrets, no AWS
credentials, hardened pods. Performance: p95 budgets after P2; PgBouncer pooling; worker mode retained.
Observability: metrics, JSON logs, trace id. Maintainability: Deptrac layers intact, no new class-type
directories without maintainer approval (`code-organization`). Portability: SMTP, Kafka, PostgreSQL,
Valkey, no cloud SDK.

## 8. Skills that govern the later implementation (repo rules)

`database-migrations` and `query-performance-analysis` need updating for PostgreSQL (the former still says
MySQL); `cache-management` is unaffected; `observability-instrumentation` is rewritten for Prometheus;
`structurizr-architecture-sync` (`workspace.dsl` has `sqs`, `ses`, `database` components) is run in S14.5
and S33.10; `load-testing` runs in S14.13; `documentation-sync` runs at the end of every story. Editing
`.claude/**` is a maintainer action and is not part of this planning PR.
