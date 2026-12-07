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
  supervisord, 2 programs x 10 consumers       Valkey (standalone, TLS, ACL user)
  image runs as root, generates keys, bakes .env   workers x3 + outbox relay; PreSync migrate Job
  ECR (OIDC publish workflow)                      non-root read-only image; keys from SealedSecret
                                                   GHCR digest, cosign, deploy/prod promotion
                                                   verify Jobs in TEST, reviewer on prod
```

Request path in the target: caller (crm or website, flag `user-service.k8s-exposure`) -> gateway route
`deploy/routes/user-service.json` -> `user-service` Service -> Rollout pods (FrankenPHP worker mode, 2 in
prod, 1 in test). Pods reach PgBouncer (`rw` Pooler), Valkey, Kafka, the relay proxy (flags), SMTP, the avatar object store (an S3-compatible endpoint, 443) and
OAuth provider hosts on 443; nothing else (default-deny NetworkPolicy with positive egress tests).

## 2. Component view (what changes where)

| Layer                 | Component                                                                                                                                                                                                                                                                                               | Change                                                                                                     | Story                                                                             |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Domain                | entities `User`, `AuthSession`, `AuthRefreshToken`, `PasswordResetToken`, `PendingTwoFactor`, `RecoveryCode`, `SocialIdentity`, `EmailChangeRequest`, `PasskeyChallenge`, `PasskeyCredential`, `UnlinkedSocialIdentity`                                                                                 | unchanged API; docblocks about ODM updated; no attributes added                                            | S33.3                                                                             |
| Domain                | repository interfaces (11)                                                                                                                                                                                                                                                                              | unchanged signatures                                                                                       | S33.4                                                                             |
| Application           | handlers, subscribers, processors, providers                                                                                                                                                                                                                                                            | idempotency declaration added; `UserCollectionProvider` unchanged                                          | S14.2                                                                             |
| Infrastructure        | `MongoDB*Repository` x11 (nine in the User context, two in OAuth)                                                                                                                                                                                                                                       | replaced by `Doctrine*Repository` (the `MongoDB` prefix becomes `Doctrine`; names fixed in S33.4)          | S33.4                                                                             |
| Infrastructure        | `AssertPasskeyProductionReadinessCommand`, `AvatarUrlHydrationListener`, `CachedUserRepository` (ODM unit of work)                                                                                                                                                                                      | ported to PostgreSQL index assertion, ORM `postLoad`, ORM `UnitOfWork`                                     | S33.3, S33.4                                                                      |
| Infrastructure        | `MongoDBWriteResultCounter`                                                                                                                                                                                                                                                                             | deleted with the MongoDB repositories; no Doctrine repository uses it; counts come from `executeStatement` | S33.10                                                                            |
| Infrastructure        | five DoctrineTypes                                                                                                                                                                                                                                                                                      | DBAL twins added; ODM classes deleted                                                                      | S33.3, S33.10                                                                     |
| Infrastructure        | five League adapters                                                                                                                                                                                                                                                                                    | ported                                                                                                     | S33.5                                                                             |
| Infrastructure        | Backfill command trio and the has-password and 2FA-encryption backfills                                                                                                                                                                                                                                 | deleted (legacy repair, run on the old release before an A1-false export), see `US-ADR-4`                  | S33.10                                                                            |
| Shared Infrastructure | EMF observability (58 files)                                                                                                                                                                                                                                                                            | replaced by Prometheus adapter; EMF removed                                                                | S14.4                                                                             |
| Shared Infrastructure | `ResilientAsyncEventDispatcher`, `DomainEventMessageHandler`, `DomainEventEnvelope`                                                                                                                                                                                                                     | outbox write plus relay; idempotent consumer                                                               | S14.2, S14.3                                                                      |
| Infrastructure        | `PublishAccountNotificationMessage` handler, Redis relay transports `notification-events` and `failed-notification-events`, `RdKafkaBusEnvelopePublisher`                                                                                                                                               | outbox row and relay to the topic `notifications` (US-ADR-9, F16)                                          | S14.3                                                                             |
| Internal              | `DBCheckSubscriber`, `BrokerCheckSubscriber`                                                                                                                                                                                                                                                            | `SELECT 1`; Kafka metadata                                                                                 | S33.10 (`DBCheckSubscriber`, T33.10.4), S14.4 (`BrokerCheckSubscriber`)           |
| Config                | `doctrine_mongodb.yaml`                                                                                                                                                                                                                                                                                 | replaced by `doctrine.yaml` and `doctrine_migrations.yaml`                                                 | S33.3 (`doctrine.yaml` added), S33.10 (`doctrine_mongodb.yaml` deleted, T33.10.2) |
| Config                | `messenger.yaml`, `services.yaml`, `league_oauth2_server.yaml`                                                                                                                                                                                                                                          | new transports, aliases, adapter wiring                                                                    | S14.3, S33.4                                                                      |
| Ops                   | `Dockerfile`, compose files, `Makefile`, workflows, `infrastructure/**`                                                                                                                                                                                                                                 | per stories                                                                                                | S14.1, S14.7, S14.9                                                               |
| Deploy                | `deploy/**`                                                                                                                                                                                                                                                                                             | new                                                                                                        | S14.6 to S14.8                                                                    |
| Test                  | `behat.yml.dist` suite `deployed-smoke`, `tests/Behat/DeployedSmokeContext/`, `features/deployed_smoke/`, `Dockerfile` stage `smoke_runner`, `Makefile` `ci-release`, `smoke-deployed*`, `schemathesis-deployed`, `*-load-tests-deployed`, `check-gate-lanes`, `.github/workflows/nightly-deployed.yml` | new; the full suites stay unchanged and binding                                                            | S14.7, S14.14                                                                     |
| Application           | `AuthAuditLogEventSubscriber` (domain-event subscriber, channel `auth_audit`)                                                                                                                                                                                                                           | new                                                                                                        | S14.18                                                                            |
| Infrastructure        | `RedisAccountLockoutProvider`, `AccountLockoutStorageException`, the lockout validators                                                                                                                                                                                                                 | connection errors map to a fail-closed 503; Redis DSN with TLS and ACL user                                | S14.16                                                                            |
| Infrastructure        | `RedriveDeadLetterCommand` (`app:messenger:redrive`)                                                                                                                                                                                                                                                    | new                                                                                                        | S14.17                                                                            |

## 3. Relational schema (E33 design input, confirmed in S33.2)

Database `users` in the `pg` cluster, schema `public`, login `users` (per-service, NFR-15). Table and
column names are snake_case in the database; entity property names do not change. Timestamps are
`timestamptz` with microsecond precision (ODM stored millisecond UTC dates; the export tool truncates
to the millisecond and the verifier compares at millisecond precision).

| Table (from)                                           | Primary key                        | Columns and types                                                                                                                                                                                                                                                                                                                                       | Indexes and constraints                                                                                                                                                                                   |
| ------------------------------------------------------ | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `users` (User)                                         | `id uuid`                          | `email varchar(255)`, `normalized_email varchar(255) NOT NULL`, `initials varchar(255)`, `password varchar(255)`, `confirmed bool`, `two_factor_enabled bool`, `two_factor_secret text NULL`, `last_accepted_totp_timestep int8 NULL`, `has_password bool NULL` (null reads as true), `pending_email varchar(255) NULL`, `avatar_key varchar(255) NULL` | unique partial `uniq_users_normalized_email (normalized_email) WHERE normalized_email <> ''`; `idx_users_email (email)`; `idx_users_initials_id (initials, id)`; `idx_users_confirmed_id (confirmed, id)` |
| `auth_sessions`                                        | `id varchar(64)`                   | `user_id varchar(255)`, `ip_address varchar(64)`, `user_agent text`, `created_at`, `expires_at`, `revoked_at NULL`, `remember_me bool`                                                                                                                                                                                                                  | `(user_id, revoked_at)`, `(expires_at)`, `(revoked_at)`                                                                                                                                                   |
| `auth_refresh_tokens`                                  | `id varchar(64)`                   | `session_id varchar(64)`, `token_hash char(64)`, `rotated_at NULL`, `grace_used bool`, `revoked_at NULL`, `expires_at`                                                                                                                                                                                                                                  | unique `(token_hash)`; `(session_id, revoked_at)`; `(expires_at)`                                                                                                                                         |
| `password_reset_tokens`                                | `token_value char(64)`             | `user_id varchar(255)`, `expires_at`, `created_at`, `is_used bool`                                                                                                                                                                                                                                                                                      | `(user_id)`, `(expires_at)`, `(created_at)`, `(user_id, is_used, expires_at)`                                                                                                                             |
| `pending_two_factor`                                   | `id varchar(64)`                   | `user_id varchar(255)`, `created_at`, `expires_at`, `remember_me bool`, `failed_attempts int4`                                                                                                                                                                                                                                                          | `(user_id)`, `(expires_at)` (for the cleanup scan)                                                                                                                                                        |
| `recovery_codes`                                       | `id varchar(64)`                   | `user_id varchar(255)`, `code_hash text`, `used_at NULL`                                                                                                                                                                                                                                                                                                | `(user_id, used_at)`, `(used_at)`                                                                                                                                                                         |
| `social_identities`                                    | `id varchar(64)`                   | `provider varchar(32)`, `provider_id varchar(255)`, `user_id varchar(255)`, `created_at`, `last_used_at`                                                                                                                                                                                                                                                | unique `(provider, provider_id)`; unique `(user_id, provider)`; `(user_id)` (redundant with the unique pair prefix; dropped if S33.2 review agrees)                                                       |
| `email_change_requests` (EmailChangeRequest)           | `confirmation_token_hash char(64)` | `cancellation_token_hash char(64)`, `user_id varchar(255)`, `old_email varchar(255)`, `new_email varchar(255)`, `expires_at`, `created_at`                                                                                                                                                                                                              | unique `(cancellation_token_hash)`; unique `(user_id)` (one pending request per user, a newer one replaces the older by delete then insert); `(expires_at)`                                               |
| `passkey_challenges` (PasskeyChallenge)                | `id varchar(64)`                   | `purpose varchar(32)`, `challenge text`, `options text`, `created_at`, `expires_at`, `email varchar(255) NULL`, `initials varchar(255) NULL`, `display_name varchar(255) NULL`, `user_id varchar(255) NULL`, `remember_me bool`, `consumed_at NULL`                                                                                                     | `(user_id, purpose)` (reordered from the ODM `(purpose, user_id)` so `user_id` leads, US-NFR-13; S33.2 confirms the query); `(expires_at)` (cleanup scan, replaces the TTL index)                         |
| `passkey_credentials` (PasskeyCredential)              | `id varchar(64)`                   | `user_id varchar(255)`, `credential_id varchar(1400)`, `credential_record text`, `label varchar(255)`, `created_at`, `last_used_at NULL`                                                                                                                                                                                                                | unique `(credential_id)`; `(user_id)`                                                                                                                                                                     |
| `social_identity_unlinks` (UnlinkedSocialIdentity)     | `id varchar(64)`                   | `provider varchar(32)`, `provider_id varchar(255)`, `user_id varchar(255)`, `unlinked_at`                                                                                                                                                                                                                                                               | unique `(user_id, provider, provider_id)` (one tombstone per user and provider account)                                                                                                                   |
| `oauth2_clients` (Client, superclass fields flattened) | `identifier varchar(32)`           | `name`, `secret NULL`, `redirect_uris jsonb NULL`, `grants jsonb NULL`, `scopes jsonb NULL`, `active bool`, `allow_plain_text_pkce bool`                                                                                                                                                                                                                | `(active)`                                                                                                                                                                                                |
| `oauth2_access_tokens`                                 | `identifier varchar(80)`           | `expiry`, `user_identifier varchar(255) NULL`, `revoked bool`, `scopes jsonb NULL`, `client varchar(32) NOT NULL`                                                                                                                                                                                                                                       | FK `client -> oauth2_clients(identifier) ON DELETE CASCADE`; `(expiry)`, `(user_identifier)`, `(client)`                                                                                                  |
| `oauth2_authorization_codes`                           | `identifier varchar(80)`           | same shape as access tokens                                                                                                                                                                                                                                                                                                                             | same FK and indexes                                                                                                                                                                                       |
| `oauth2_refresh_tokens`                                | `identifier varchar(80)`           | `expiry`, `revoked bool`, `access_token varchar(80) NULL`                                                                                                                                                                                                                                                                                               | FK `access_token -> oauth2_access_tokens(identifier) ON DELETE SET NULL`; `(expiry)`, `(access_token)`                                                                                                    |

Plus migration-owned tables: `doctrine_migration_versions`, the outbox table `outbox_messages` (wired by a migration in S14.3) and the
idempotency table `processed_messages` (wired by a migration in S14.2) (shapes defined by the php-service-template package in E13) and the mail-delivery record `mail_deliveries` of US-ADR-9 (owned by this repository,
created by a migration in S14.2).

Column widths are initial values; S33.2 confirms them against factories, fixtures and the A1 inventory
(for example `user_id` must accept service-principal subjects used by integration tests, which are not
UUIDs, so it stays `varchar`). The 15 document tables above are the 15 collections of the ODM mapping (the four new ones are `email_change_requests`, `passkey_challenges`, `passkey_credentials`, `social_identity_unlinks`). Every table that holds per-user data carries `user_id` (or `user_identifier`) as an indexed column, the distribution key a later shard split would use; the OAuth client registry is global reference data, and `outbox_messages` and `mail_deliveries` are keyed by event id. No customer-tenant key exists on any table (US-NFR-13).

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
client-to-token and client-to-code references get no foreign key, or a foreign key without `ON DELETE CASCADE`
(`SET NULL` stays allowed for access token to refresh token). The owner decided OQ-7 on 2026-12-06, option A:
no cascade. `ClientManager::remove` deletes no tokens explicitly; tokens of a removed client are removed only
when they expire, as on ODM, and the pinning test B19 (T33.1.8) stays the guard on both implementations.
Alternatives rejected:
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
UPDATE passkey_challenges SET consumed_at = :now
 WHERE id = :id AND purpose = :p AND expires_at > :now AND consumed_at IS NULL [AND user_id = :u]; -- rows = 1 claims
UPDATE passkey_credentials SET credential_record = :new, last_used_at = :t
 WHERE id = :id AND credential_record = :expected;                                          -- rows = 1 wins
DELETE FROM email_change_requests WHERE confirmation_token_hash = :h RETURNING *;          -- row = the winner
UPDATE auth_refresh_tokens SET rotated_at = :t, grace_used = true
 WHERE session_id = :s AND rotated_at IS NULL AND revoked_at IS NULL AND id <> :keep;      -- supersede
INSERT INTO social_identity_unlinks (...) VALUES (...)
 ON CONFLICT (user_id, provider, provider_id) DO NOTHING;                                   -- first tombstone wins
```

The same pattern covers the guards added after the first inventory (appendix A, B27 to B33): the passkey
challenge claim (a strict `expires_at > now`, unlike `consumeIfActive`), the passkey credential
compare-and-swap on the stored record, the e-mail change consume (`DELETE ... RETURNING` on the cancellation
column as well), the session-wide supersede of refresh tokens, and the unlink tombstone upsert. The pair
`removeAndRecordUnlink` and `saveAndForgetUnlink` of `SocialIdentityRepositoryInterface` run in one database
transaction on PostgreSQL (the ODM flush order "insert before remove" is only an approximation of that), so
a crash can no longer leave an identity without its tombstone or a stale tombstone behind; a unique violation
is mapped to `ProviderAlreadyLinkedException` or `ProviderAccountAlreadyLinkedException` by constraint name.

They run through DBAL (`Connection::executeStatement`) or DQL bulk statements, never through a read then
`flush()`, so PostgreSQL's row lock serializes two writers and the loser sees zero rows (READ COMMITTED
re-checks the predicate after the winner commits). Identity-map handling copies today's code per method
(research 3.5, appendix A B24 and B25): `revokeBySessionId`, `revokeOtherActiveByUserId`, `supersedeActiveBySessionId` and the `RecoveryCode` `deleteByUserId` clear the entity class when rows changed; `PasskeyCredential` `deleteByUserId` clears it unconditionally; `EmailChangeRequest` `deleteByUserId` never clears it; `markAsUsedIfUnused` updates the managed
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
`MongoDBUserRepository` and the `app:backfill-user-normalized-emails` command are not ported, and neither are
`app:backfill-social-accounts-has-password` and `app:encrypt-plaintext-two-factor-secrets` (raw Mongo
collection repairs of rows written before those fields existed). Under A1-false the runbook runs both on the
old release before the snapshot, and the export tool copies `has_password` as stored (null stays null) and
classifies a user with a plaintext 2FA secret as report-only under the eligibility and exclusion policy of US-ADR-14 (excluded from the export and verify counts, reported and verified separately). These commands are not ported: a new
database starts clean (A1-true), and the export tool (US-ADR-14) computes `normalized_email` for every
exported row and reports collisions instead of inserting them. Why: porting a repair path for a state that
cannot exist in PostgreSQL adds code that needs 100 percent coverage and MSI. Risk: A1-false data with
case-colliding e-mails; mitigated by the verifier report and a human decision before import.

### US-ADR-5 Pending-2FA expiry by a cleanup command and CronJob

Decision: PostgreSQL stays the store; `consumeIfActive` keeps its `expires_at >= now` predicate (so
correctness never depends on cleanup; the same holds for `passkey_challenges`, whose `claimActive` keeps `expires_at > now`); a Symfony command `app:cleanup-expired-pending-two-factor` deletes
rows with `expires_at < now() - interval '1 hour'` in bounded batches; a twin command `app:cleanup-expired-passkey-challenges` does the same for `passkey_challenges` (the second TTL index of the ODM mapping); both are run by a CronJob every five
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

Decision: runtime traffic uses the Pooler (`rw`, transaction mode); the PreSync migration Job (and the
export and verifier tools) always connect to the CNPG `-rw` service, never the Pooler (org decision C4). S21.5
confirms the lock behaviour as evidence for that decision. Code rules,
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

| Today                        | Target topic and consumer group                                                                                                                                                                                                                               | Notes                                                                                                  |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `domain-events`              | `user.events.v1` (key = aggregate id, normally user id), retry `user.events.v1.retry`, DLQ `user.events.v1.dlq`                                                                                                                                               | produced through the outbox relay, consumed by user-service workers (subscribers) and by the gateway   |
| `send-email`                 | `user.mail.v1`, retry and DLQ                                                                                                                                                                                                                                 | internal only; key = recipient user id                                                                 |
| `insert-user-batch`          | `user.registrations.v1`, retry and DLQ                                                                                                                                                                                                                        | internal; key = new user id (prevents interleaving per user)                                           |
| `notification-events`        | the existing company Kafka topic `notifications` (not `user.`-prefixed; it is the single `KAFKA_TOPIC` of notification-service), key = `BusEnvelope::key()` (user id, else envelope id), retry `user.notifications.v1.retry`, DLQ `user.notifications.v1.dlq` | written through the outbox, replaces the Redis relay and the direct `RdKafkaBusEnvelopePublisher` call |
| `failed-notification-events` | replaced by `user.notifications.v1.dlq`                                                                                                                                                                                                                       | replay by the documented command                                                                       |
| `failed-*` transports        | replaced by the DLQ topics                                                                                                                                                                                                                                    | replay by a documented command, not auto-consumed                                                      |

Account notifications (finding F16): `notification-events` and `failed-notification-events` are today a Redis
DSN pair (`NOTIFICATION_EVENTS_TRANSPORT_DSN`, `FAILED_NOTIFICATION_EVENTS_TRANSPORT_DSN`) in front of a
direct `ext-rdkafka` producer that writes the topic `notifications` (retry 8 times from 1 s up to 5 min,
about 20 minutes in total). They map onto the shared Kafka transport and the outbox: the
`PublishAccountNotificationMessage` becomes an outbox row written in the aggregate transaction, the relay
publishes it to `notifications` with the same record (JSON `BusEnvelope`, at most 64 KiB, UUID v5 envelope
ids, key = user id), and the Redis relay, both Redis DSN keys and the `messenger-consume-notification-events`
program are dropped. The outbox keeps the property the Redis queue gave (a broker outage never fails the
request) and adds durability. The relay keeps the retry budget as its publish retry policy, then the row goes to the
DLQ topic. `ACCOUNT_NOTIFICATIONS_ENABLED` stays the kill switch. A contract test pins the record bytes
against `BusEnvelopeEncoder`; if the shared transport cannot reproduce that record format, the relay for
this route keeps `RdKafkaBusEnvelopePublisher` as its publisher behind the outbox. Because `notifications`
is outside the `user.` prefix that `kafka-provision` enforces, the `kafka.acls` write grant on it is an
explicit platform dependency (T14.3.5). No new worker Deployment is needed: the outbox relay serves both topics.

Dead-letter retention and redrive (`US-ADR-19`): every `.dlq` topic keeps records at least 14 days, the retention of
the two failure queues of the AWS stack (1,209,600 seconds in `messaging.py` of the legacy infrastructure
repository); a dead-lettered record carries `x-error-class`, a scrubbed `x-error-message` and `x-attempts`.

Outbox: the domain events recorded by an aggregate are inserted into `outbox_messages` inside the same
transaction as the aggregate write (this replaces the never-throws dispatch of `ResilientAsyncEventDispatcher`
and its `SqsDispatchFailureMetric`); a relay worker publishes and marks rows. An event is written to the outbox once, atomically with the
aggregate, and is published to Kafka at least once: a crash between the broker acknowledgement and the
`published_at` update publishes the row again. A duplicate carries the same `event_id` (UUID v7), and every
consumer deduplicates by it. The relay producer sets `enable.idempotence=true` to remove duplicates caused
by producer retries; this narrows the duplicate window but does not make publication exactly-once.
Idempotency of transactional effects: the E13 middleware records `(consumer, event_id)` in
`processed_messages` inside the handler's transaction, so a redelivered message changes the database once.

Atomicity window before S33.4: S14.2 can merge before S33.4 (wave 3 against wave 4), and until then `processed_messages` commits in PostgreSQL while aggregate effects are still written to MongoDB, so the marker and the effect are not one transaction. The window is bounded: it ends when S33.4 merges (S14.3 waits for both); no production switch happens inside it (S14.13 needs S33.10 through S14.9); inside it the handlers keep today's at-least-once behaviour, so a crash between the two writes repeats the effect exactly as it does today and never does worse; and the aggregate-effect double-delivery cases of T14.2.6 run once S33.4 has merged, while the mail-claim and PostgreSQL-effect cases run at S14.2.

E-mail is not transactional with the database, and a deterministic message id alone does not make SMTP
delivery idempotent: a crash between `send()` and the commit of `processed_messages` would send the mail a
second time. Subscribers with non-transactional effects therefore use a durable delivery record, the table
`mail_deliveries` (`event_id`, `subscriber`, `status` in `claimed` or `sent`, `lease_token`,
`lease_expires_at`, `sent_at`) with a unique key on `(event_id, subscriber)`:

1. Claim before send: `INSERT ... ON CONFLICT (event_id, subscriber) DO NOTHING` with a fresh random
   `lease_token` and `lease_expires_at = now() + lease`. One row inserted means the claim is won. Zero rows
   means the row is read: `sent` acknowledges the message without sending; `claimed` with a live lease
   fails the message so the Messenger retry returns later; `claimed` with an expired lease is taken over by
   `UPDATE mail_deliveries SET lease_token = :new, lease_expires_at = :new_expiry WHERE event_id = :e AND
subscriber = :s AND status = 'claimed' AND lease_expires_at < now()` (one row: taken over; zero rows: lost
   the race, retry later). The claim, the takeover, the mark and the release each run and commit in their own
   short transaction on a separate connection (or before and after the handler transaction), never inside the
   `doctrine_transaction` of the message. If zero rows are inserted and the follow-up read finds no row (the
   claim was just released), retry the claim at once. The retry schedule of `user.mail.v1` and of every
   subscriber that uses `mail_deliveries` must be longer in total than the lease (first retry delay at least
   the lease, or a live-lease result that does not use up a retry). This is asserted by a configuration
   test in T14.2.6.
2. Send with the deterministic header `Message-ID: <sha256(event_id . subscriber)@user-service>`, the same on
   every attempt.
3. Mark after send: `UPDATE mail_deliveries SET status = 'sent', sent_at = now() WHERE event_id = :e AND
subscriber = :s AND lease_token = :token`. The token is the fencing check: a worker whose lease was taken
   over updates zero rows and records a metric. A send that fails before the provider accepts the mail
   releases the claim by `DELETE ... WHERE event_id = :e AND subscriber = :s AND lease_token = :token`, so
   the retry can claim at once.

The lease is longer than the SMTP timeout of US-FR-3 plus a margin. Delivery is **at-least-once**, not
exactly-once: if the provider accepts the mail and the process dies, or the lease expires during a slow
send, before step 3 completes, the next claimant sends the mail again. This residual window is accepted
(risk R8 in section 6). It is mitigated by the stable `Message-ID` (providers and mail clients that dedupe
by it suppress the copy), by the lease length, and by a counter of lease takeovers that makes the rate
visible. `DomainEventMessageHandler`'s "log, emit metric, acknowledge" policy is kept only for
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
canonical JSON hashes and a table-level checksum, at millisecond precision for dates. Both cover all 15 collections and apply one eligibility and exclusion policy, implemented once in `LegacyStoreReader` (allow-list LT-1) and called by both commands. A record is excluded when it is (a) a `passkey_challenges` row that is expired or consumed at the snapshot time (rows live for `PASSKEY_CHALLENGE_TTL_SECONDS`), (b) a `users` row with a plaintext 2FA secret (report-only: it is never imported, because the secret would break US-NFR-6; the runbook runs the encrypt backfill on the old release first, and the cutover gate requires zero such rows or a recorded maintainer decision), or (c) a row that depends by foreign key on an excluded user. The export writes only eligible records and an exclusion report (collection, id, reason, count per reason). The verifier compares counts, per-record hashes and the table checksum over the eligible set (the source filtered by the same policy against the target) and verifies the excluded set separately: the per-reason counts and id lists equal the exclusion report, no excluded id exists in the target, and the report hash is recorded; a record that is in both sets or in neither fails the run. Isolation from the
runtime (corrected by the independent review, IR-U01, because Composer has no named dependency groups and
the S33.10 gates would otherwise fail on the tooling): `mongodb/mongodb` is declared in `require-dev` only,
`ext-mongodb` is installed today in `frankenphp_base`, which every stage inherits, so S33.10 moves the install out of the base: it stays only in the dev/test stage and in a dedicated `legacy_migration` image stage (built from the dev stage,
never promoted) and never in `frankenphp_prod` or the worker stages; the two commands and `LegacyStoreReader` are registered only in
a dedicated Symfony environment `legacy` (`config/services_legacy.yaml`, excluded from the default resource
scan) so the prod container never compiles a service that needs the driver. The S33.10 gates are scoped
accordingly. The MongoDB gates and the removal of US-FR-13 and US-FR-27 apply to production and runtime
images (`frankenphp_prod` and the worker stages), production Composer requirements (`require` and the
lock's non-dev packages) and the normal CI and compose paths (`docker-compose.yml`,
`docker-compose.override.yml`, `docker-compose.load-tests.yml`, `.github/workflows/**`, `.env*`, `src/`
outside the allow-list, `config/` outside the allow-list). They do not apply to the isolated legacy tooling,
which is the explicit allow-list below, matched by exact path and never by pattern:

| Id   | Exact path or artifact                                                                                                                                                                                                                              | Planned by         |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| LT-1 | `src/User/Infrastructure/Adapter/LegacyStoreReader.php`                                                                                                                                                                                             | T33.11.1           |
| LT-2 | `src/User/Infrastructure/Command/ExportLegacyStoreCommand.php`                                                                                                                                                                                      | T33.11.2           |
| LT-3 | `src/User/Infrastructure/Command/VerifyLegacyStoreCommand.php`                                                                                                                                                                                      | T33.11.3           |
| LT-4 | `config/services_legacy.yaml` and the three exclusion lines in `config/services.yaml`                                                                                                                                                               | T33.11.1           |
| LT-5 | `Dockerfile`: stage `legacy_migration` and the `ext-mongodb` install in the dev/test stage (never in `frankenphp_prod` or the worker stages); `mongodb/mongodb` in `require-dev` of `composer.json` and its `packages-dev` entry in `composer.lock` | T33.11.1           |
| LT-6 | `docker-compose.rehearsal.yml` (MongoDB fixture container) and the `Makefile` targets `rehearsal-up` and `legacy-migration-tests` with the `tests/Integration/Migration` exclusion in `phpunit.xml.dist`                                            | T33.11.4, T33.11.5 |
| LT-7 | `tests/Integration/Migration/**`, `tests/Unit/User/Infrastructure/Adapter/LegacyStoreReaderTest.php`, `tests/Unit/User/Infrastructure/Command/{Export,Verify}LegacyStoreCommandTest.php`                                                            | T33.11.5           |
| LT-8 | `deploy/chart/templates/job-import.yaml` (disabled by default)                                                                                                                                                                                      | T33.12.2           |
| LT-9 | `docs/data-migration-runbook.md`                                                                                                                                                                                                                    | T33.12.1, T14.11.1 |

`no-odm-check` and `no-legacy-store-check` skip exactly these paths and fail on a planted reference
anywhere else. The commands are tested against a fixture MongoDB container that exists only in the rehearsal
compose profile (LT-6). Deletion point: task T14.11.4, a follow-up that does not block closing S14.11, deletes LT-1 to LT-9 together
with their allow-list entries only after the production switch (after S14.13 and the exposure ladder at 100
percent) is recorded on #572, or after the decommission of the tooling is recorded when A1 is true; from
then on both gates run without exceptions.

### US-ADR-15 Test architecture on PostgreSQL

Decision: compose service `database` becomes `postgres:19` (pinned by digest in CI) with a test database
reset by `make setup-test-db` that drops and recreates the schema from migrations (`doctrine:migrations:migrate`)
so tests exercise the migrations themselves, then `app:seed-test-oauth-client`. Unit tests keep mocking
`EntityManagerInterface`/DBAL connections as today they mock `DocumentManager`; behavioural proof for the
SQL lives in integration tests (repository, adapter, guard, constraint, Pooler). Behat `EnvironmentKernel`
swaps the database URL instead of the MongoDB connection definition. Memory tests reset the new service ids.

### US-ADR-16 CD test gate: three layers, full lanes stay binding

Decision: the release is gated in three layers, and no layer replaces a lane that ran before (org decision P-D6).
L1: `publish.yml` passes `quality_target: ci-release`, a Make target that runs `make start`, the whole of `make ci`
and `git diff --exit-code` on the exact merged SHA with no cloud or registry credentials; this keeps the gate of
today's `publish-poc-images.yml`. L2: an Argo Rollouts pre-promotion analysis runs three Jobs in TEST (deployed
Behat smoke, Schemathesis on the live contract, k6 smoke) and writes `deploy/verify`; a service that declares no
verify Job fails. L3: in prod a read-only post-sync smoke is a canary analysis step beside the probes, and a failure
rolls back. The deployed Behat smoke is a separate suite with an HTTP-only context because the existing contexts
use the Symfony kernel and the database in process (F18); it is a subset, so the full Behat suite stays binding on
every pull request and on the merged SHA, and the stateful Schemathesis run stays in `make ci`. `check-gate-lanes`
fails when a lane disappears or is loosened. Consequences: a second image (`smoke_runner`) is built and signed
from the same SHA (assumption A4); the prod suite cannot test authenticated flows (accepted residual).

### US-ADR-17 Authentication audit events

Decision: a domain-event subscriber (`AuthAuditLogEventSubscriber`) writes one structured line per authentication
event to the Monolog channel `auth_audit` (`audit_event`, `user_id`, `source_ip`, `session_id`, `outcome`,
`event_id`, `trace_id`). The events already carry `ipAddress`, so no request-time code is added. The user id is
used when the account exists; for an unknown account the line holds the salted SHA-256 of the normalized e-mail,
never the e-mail. Fields come from an allow-list, not from `toArray()`, and `SensitiveDataRedactionProcessor`
runs on the channel. Vector routes the channel to the 400-day audit lane (S36.15); the hot store keeps 3 days.
Trade-off: the subscriber runs in `worker-events`, so a consumer outage delays audit lines (they wait in the outbox
and the topic and the lag alert fires) and a redelivery repeats a line with the same `event_id`; a request-time
write was rejected because it would add a log dependency to every sign-in path.

### US-ADR-18 Behaviour when Valkey is lost

Decision: Valkey holds lockout counters and locks, OAuth state, the token store, rate-limiter state and caches.
When the store is unreachable, sign-in and passkey sign-in fail closed: the provider maps a connection error to
`AccountLockoutStorageException` and the API answers 503 with `Retry-After`, creates no session and never skips the
lockout check. After a loss the counters and locks restart empty; the effect (an attacker gets a fresh attempt
window) is accepted and bounded by the in-app sign-in limiters and the edge rate limit. The client uses `rediss://`
with an ACL user (S36.42). Today's behaviour is observed first (F20) and the decision is checked against it.

### US-ADR-19 Dead-letter retention and redrive

Decision: every `.dlq` topic is declared with `retention.ms` of at least 1,209,600,000 (14 days); `app:messenger:redrive`
republishes dead-lettered records to the source topic with the original `event_id` and consumers deduplicate by it,
so a redriven or snapshot-restored record has one effect. Alerts fire for consumer lag, for any record sitting in a
dead-letter topic and for the outbox backlog age. The broker stays a single node with replication factor 1 (P-D7);
the outbox is what keeps events during an outage.

## 5. Deployment architecture and dependency map

```text
S21.1 -> S21.2, S21.3 -> S21.5            (P0; S28.2 independent)
S33.1 -> S33.2 -> S33.3 -> S33.4 -> S33.5, S33.6 ... S33.10 -> S14.9
                    \-> S33.7 ----------/        S33.8, S33.9 -> S33.10
S33.4 -> S33.11 -> S33.12 (A1-false) -> S14.11
S13.1 -> S14.1 -> S14.6, S14.7 -> S14.8 (needs S33.3), S14.10, S14.12 -> S14.13 (needs S14.9)
S13.3 -> S14.2 -> S14.3 -> S14.5
repo-level extra edges (not in the org file; IR-U03, IR-U04, RF-1):
  S33.3 -> S14.2     idempotency table lives in the migrated schema
  S33.4 -> S14.3     outbox shares the transaction with aggregates already in PostgreSQL
  S14.4 -> S14.3     T14.4.6 moves BrokerCheckSubscriber off SQS before LocalStack goes
  S33.4 -> S33.6     T33.6.2 and T33.6.3 extend DoctrineUserRepository of T33.4.1
  S14.7 -> S33.7     the CronJob template needs the chart (the command itself can merge first)
  S14.7 -> S33.12    the import Job template needs the chart
S13.5 -> S14.4
parity stories (org E14 and E36):
  S14.8, S36.2 -> S14.14      verify Jobs after the workers and the template exist
  S14.4, S36.19, S36.11 -> S14.15
  S5.5, S36.42 -> S14.16
  S14.3, S5.3 -> S14.17 -> S14.12 -> S14.13
  S14.4, S36.15 -> S14.18
  S14.14, S14.16, S14.17, S14.18, S36.44 -> S14.12 and S14.13
repo-level additions (not in the org file): S36.1 -> T14.7.9, S36.41 -> T14.7.10, S36.28 and S36.32 -> T14.7.11,
  S36.36 -> T14.10.5
```

Phase P3 waves for this repository (from the current org sequencing plan): wave 1 S33.1, S14.16; wave 2 S33.2,
S14.1; wave 3 S33.3, S14.4, S14.6, S14.7; wave 4 S33.4, S33.6, S33.7, S14.2, S14.8, S14.10, S14.15, S14.18; wave 5
S33.5, S33.8, S33.9, S33.11, S14.3, S14.14; wave 6 S33.10, S33.12, S14.5, S14.17; wave 7 S14.9, S14.11, S14.12;
wave 8 S14.13. P0 wave: S21.1 (wave 1), S21.2, S21.3, S28.2 (wave 2), S21.5 (wave 4). With the repo-level extra
edges only S33.6 moves, from wave 4 to wave 5. The critical path stays 31 days at the org sizes; the chain
S33.4, S14.3, S14.17, S14.12, S14.13 ties with it (see `epics.md` section 4).

## 6. Risks and mitigations (repo level)

| ID     | Risk                                                                                                                                                                                                                                                                                         | Likelihood / impact | Mitigation                                                                                                   | Story               |
| ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------ | ------------------- |
| R4     | ORM behaviour drift in adapters, guards, types, index, expiry                                                                                                                                                                                                                                | M / H               | pinning tests first; matrix of behaviours; P0 slices                                                         | S33.1, S21.3        |
| R8     | duplicate side effects on redelivery; residual duplicate e-mail after the provider accepts and before the delivery record is marked (accepted)                                                                                                                                               | M / M               | idempotency per handler and subscriber; static check                                                         | S14.2               |
| R36    | export loses or alters records                                                                                                                                                                                                                                                               | M / H               | export through the mapping, dual-read, checksums, rehearsal, old store kept                                  | S33.11, S33.12      |
| R39    | schedule                                                                                                                                                                                                                                                                                     | M / M               | S21.6 reconciliation; compose-only tasks first                                                               | all                 |
| US-R1  | closed `EntityManager` after a failed flush in a worker                                                                                                                                                                                                                                      | M / H               | reset policy and test                                                                                        | S33.4               |
| US-R2  | 100 percent coverage and MSI make the rewrite of 102 test files the main cost                                                                                                                                                                                                                | H / M               | estimate reconciliation; keep unit tests thin, put SQL proof in integration tests                            | S33.4, S33.5        |
| US-R3  | PgBouncer transaction mode breaks prepared statements or migrator locks                                                                                                                                                                                                                      | M / M               | S21.5; `-rw` service for the migration Job (org C4)                                                          | S21.5, S33.9        |
| US-R4  | outbox plus idempotency add latency and a new failure mode to registration                                                                                                                                                                                                                   | M / M               | load test registration; relay lag alert; rollback by flag                                                    | S14.3, S14.13       |
| US-R5  | key regeneration under A1-false invalidates tokens and 2FA                                                                                                                                                                                                                                   | L / H               | fingerprint check; human-only sealing                                                                        | S14.10              |
| US-R6  | `make deptrac --fail-on-uncovered` needs new vendor layers (`Prometheus`, `OpenFeature`, the shared Kafka package) and the `Aws` layer becomes empty (or, if OQ-8 keeps the S3 client, is narrowed to the avatar-store paths and loses its `Application` entry); `deptrac.yaml` is protected | M / L               | one maintainer-labelled PR step, batched; stale `phpinsights.php` exempt entries are harmless and left alone | S14.4, S14.5, S14.6 |
| US-R7  | `user.events.v1` leaks PII                                                                                                                                                                                                                                                                   | M / H               | field allow-list schema test, OQ-1                                                                           | S14.3               |
| US-R8  | the deployed smoke is read as a replacement for a legacy lane                                                                                                                                                                                                                                | M / H               | test-gate map, `check-gate-lanes`, full Behat on every pull request and on the merged SHA (`US-ADR-16`)      | S14.14, S14.9       |
| US-R9  | the deployed smoke leaves accounts in TEST or runs write calls in prod                                                                                                                                                                                                                       | M / M               | synthetic accounts, cleanup that fails the Job, read-only prod suite enforced by the template                | S14.14              |
| US-R10 | audit lines keep a source address for 400 days (personal data)                                                                                                                                                                                                                               | M / M               | allow-listed fields, no e-mail, locked archive, OQ-11 privacy review                                         | S14.18              |
| US-R11 | the prod reviewer gate slows an incident fix or is bypassed                                                                                                                                                                                                                                  | L / M               | expedited path keeps the reviewer and is logged; OQ-10                                                       | S14.7               |
| US-R12 | single-zone outage is a rebuild with an RTO in hours, where the AWS stack used two zones                                                                                                                                                                                                     | L / H               | accepted by the owner (P-D7); measured RTO and RPO signed before any step above 5 percent                    | S14.13, S14.12      |

## 7. Quality attribute view

Availability: canary with verify Jobs in TEST and an analysis step in prod, PDB, 2 replicas, expand-only migrations; one zone only, an accepted trade-off (P-D7) with measured RTO and RPO. Consistency: single database transaction for
aggregate plus outbox; guards atomic. Security: unchanged hashing and encryption, keys from Secrets, no AWS
credentials, hardened pods. Performance: p95 budgets after P2; PgBouncer pooling; worker mode retained.
Observability: metrics, JSON logs, trace id, a Perses dashboard, alert rules with runbook links, Slack and issue routing, authentication audit lines in a 400-day archive. Maintainability: Deptrac layers intact, no new class-type
directories without maintainer approval (`code-organization`). Portability: SMTP, Kafka, PostgreSQL,
Valkey, no cloud SDK.

## 8. Skills that govern the later implementation (repo rules)

`database-migrations` and `query-performance-analysis` need updating for PostgreSQL (the former still says
MySQL); `cache-management` is unaffected; `observability-instrumentation` is rewritten for Prometheus;
`structurizr-architecture-sync` (`workspace.dsl` has `sqs`, `ses`, `database` components) is run in S14.5
and S33.10; `load-testing` runs in S14.13 and S14.14 (the deployed k6 smoke); `documentation-sync` runs at the end of every story. Editing
`.claude/**` is a maintainer action and is not part of this planning PR.
