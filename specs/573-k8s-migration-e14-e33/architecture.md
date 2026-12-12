# Architecture: user-service on Kubernetes with Doctrine ORM on PostgreSQL

Bundle: `specs/573-k8s-migration-e14-e33/` · Predecessors: `research.md`, `product-brief.md`, `prd.md` ·
Org architecture and ADRs: `specs/issue-307-k8s-native-platform/architecture.md` in
VilnaCRM-Org/bootstrap-infrastructure#311 (ADR-4 is the Pooler decision). Repo ADRs are prefixed
`US-ADR-`. Bounded contexts and layers (Domain, Application, Infrastructure, Deptrac) do not change.

## 1. Current and target at a glance

```text
LEGACY (AWS)                                        TARGET (Kubernetes, in the cluster)
-------------------------------------------     -------------------------------------------------
client -> API Gateway/ALB -> FrankenPHP         client -> Cloudflare Tunnel -> gateway -> Rollout
  Doctrine ODM  -> MongoDB / DocumentDB            Doctrine ORM -> PgBouncer (CNPG Pooler, txn mode)
  Messenger     -> SQS (+ LocalStack in dev)                      -> PostgreSQL 19 database `users`
  EMF           -> CloudWatch (via stdout)         Messenger     -> shared Kafka transport (+ outbox)
  Symfony Mailer-> SES API (ECS task role)         Prometheus    -> /metrics (management port) -> VM
  cache/lockout/OAuth state/limiter -> Redis       SMTP (SES over 587, SealedSecret) via MAILER_DSN
  supervisord, 2 programs x 10 consumers       Valkey (Sentinel in prod, TLS, ACL)
  image runs as root, generates keys, bakes .env   workers x2 + outbox relay; PreSync migrate Job
  ECR (OIDC publish workflow)                      non-root read-only image; keys from SealedSecret
                                                   GHCR digest, cosign, deploy/prod promotion
                                                   verify Jobs in TEST, reviewer on prod
```

Request path in the target: caller (crm or website, flag `user-service.k8s-exposure`) -> Cloudflare Tunnel (the only public entry; the edge is a ClusterIP Service) -> gateway route
`deploy/routes/user-service.json` -> `user-service` Service -> Rollout pods (FrankenPHP worker mode, 2 in
prod, 1 in test). Pods reach PgBouncer (`rw` Pooler), Valkey, Kafka, the relay proxy (flags), SMTP (587, through the external egress class), the avatar object store (an S3-compatible endpoint, 443: Cloudflare R2 on the target platform, because no AWS bucket remains besides the Pulumi state bucket) and
OAuth provider hosts, and nothing else (default-deny NetworkPolicy with positive egress tests). A pod that needs an external destination carries the label `vilna.io/egress=external`, which enables the org egress class 3: `0.0.0.0/0` minus RFC1918, link-local and the node IPs, on ports 443 and 587.
The labelled pods are the web pods (OAuth providers and the R2 avatar store, 443) and the three mail-sending workers (587). The residual is that the k3s network policy controller (kube-router) has no FQDN rules, so a labelled pod can reach any public host on those ports (US-ADR-11).

Hosting target (org decision of 2026-12-12, plan version 1.3, issue #307): one HA k3s cluster on three Contabo Cloud VPS 8 nodes (8 vCPU and 24 GB each) in the EU, with embedded etcd and flannel `wireguard-native`, shared by every service. Test and prod are namespaces of it, `user-service` and `user-service-test`, isolated by quotas, a lower PriorityClass for test and a
default-deny NetworkPolicy. A rehearsal node in a second region takes cluster upgrades first, restores the PostgreSQL backups every week and is the warm standby for the loss of the EU site. Cloudflare Tunnel is the only public entry and the edge runs as a ClusterIP Service; cert-manager issues origin certificates with DNS-01; storage is `local-path` on NVMe, claimed only by
the platform's CloudNativePG, Kafka and Valkey volumes. PostgreSQL runs on CloudNativePG with backups to Cloudflare R2, in prod Kafka has three KRaft brokers with replication factor 3 and no backup (disaster recovery is the outbox replay; test has one broker with replication factor 1) and prod Valkey runs behind Sentinel. What remains on AWS is Amazon SES (mail stays SES over
SMTP), the Pulumi state bucket with its KMS key, Budgets,
EventBridge, CloudTrail and Access Analyzer; the service holds no AWS IAM credentials (the web pods hold only an R2 S3 API token for the avatar store).

## 2. Component view (what changes where)

- **Layer:** Domain
  - Component: entities `User`, `AuthSession`, `AuthRefreshToken`, `PasswordResetToken`, `PendingTwoFactor`, `RecoveryCode`, `SocialIdentity`, `EmailChangeRequest`, `PasskeyChallenge`, `PasskeyCredential`, `UnlinkedSocialIdentity`
  - Change: unchanged API; docblocks about ODM updated; no attributes added
  - Story: S33.3
- **Layer:** Domain
  - Component: repository interfaces (11)
  - Change: unchanged signatures
  - Story: S33.4
- **Layer:** Application
  - Component: handlers, subscribers, processors, providers
  - Change: idempotency declaration added; `UserCollectionProvider` unchanged
  - Story: S14.2
- **Layer:** Infrastructure
  - Component: `MongoDB*Repository` x11 (nine in the User context, two in OAuth)
  - Change: replaced by `Doctrine*Repository` (the `MongoDB` prefix becomes `Doctrine`; names fixed in S33.4)
  - Story: S33.4
- **Layer:** Infrastructure
  - Component: `AssertPasskeyProductionReadinessCommand`, `AvatarUrlHydrationListener`, `CachedUserRepository` (ODM unit of work)
  - Change: ported to PostgreSQL index assertion, ORM `postLoad`, ORM `UnitOfWork`
  - Story: S33.3, S33.4
- **Layer:** Infrastructure
  - Component: `MongoDBWriteResultCounter`
  - Change: deleted with the MongoDB repositories; no Doctrine repository uses it; counts come from `executeStatement`
  - Story: S33.10
- **Layer:** Infrastructure
  - Component: five DoctrineTypes
  - Change: DBAL twins added; ODM classes deleted
  - Story: S33.3, S33.10
- **Layer:** Infrastructure
  - Component: five League adapters
  - Change: ported
  - Story: S33.5
- **Layer:** Infrastructure
  - Component: Backfill command trio and the has-password and 2FA-encryption backfills
  - Change: deleted (legacy repair, run on the old release before an A1-false export), see `US-ADR-4`
  - Story: S33.10
- **Layer:** Shared Infrastructure
  - Component: EMF observability (58 files)
  - Change: replaced by Prometheus adapter; EMF removed
  - Story: S14.4
- **Layer:** Shared Infrastructure
  - Component: `ResilientAsyncEventDispatcher`, `DomainEventMessageHandler`, `DomainEventEnvelope`
  - Change: outbox write plus relay; idempotent consumer
  - Story: S14.2, S14.3
- **Layer:** Infrastructure
  - Component: `PublishAccountNotificationMessage` handler, Redis relay transports `notification-events` and `failed-notification-events`, `RdKafkaBusEnvelopePublisher`
  - Change: outbox row and relay to the topic `notifications` (US-ADR-9, F16)
  - Story: S14.3
- **Layer:** Internal
  - Component: `DBCheckSubscriber`, `BrokerCheckSubscriber`
  - Change: `SELECT 1`; Kafka metadata
  - Story: S33.10 (`DBCheckSubscriber`, T33.10.4), S14.4 (`BrokerCheckSubscriber`)
- **Layer:** Config
  - Component: `doctrine_mongodb.yaml`
  - Change: replaced by `doctrine.yaml` and `doctrine_migrations.yaml`
  - Story: S33.3 (`doctrine.yaml` added), S33.10 (`doctrine_mongodb.yaml` deleted, T33.10.2)
- **Layer:** Config
  - Component: `messenger.yaml`, `services.yaml`, `league_oauth2_server.yaml`
  - Change: new transports, aliases, adapter wiring
  - Story: S14.3, S33.4
- **Layer:** Ops
  - Component: `Dockerfile`, compose files, `Makefile`, workflows, `infrastructure/**`
  - Change: per stories
  - Story: S14.1, S14.7, S14.9
- **Layer:** Deploy
  - Component: `deploy/**`
  - Change: new
  - Story: S14.6 to S14.8
- **Layer:** Test
  - Component: `behat.yml.dist` suite `deployed-smoke`, `tests/Behat/DeployedSmokeContext/`, `features/deployed_smoke/`, `Dockerfile` stage `smoke_runner`, `Makefile` `ci-release`, `smoke-deployed*`, `schemathesis-deployed`, `*-load-tests-deployed`, `check-gate-lanes`, `.github/workflows/nightly-deployed.yml`
  - Change: new; the full suites stay unchanged and binding
  - Story: S14.7, S14.14
- **Layer:** Application
  - Component: `AuthAuditLogEventSubscriber` (domain-event subscriber, channel `auth_audit`)
  - Change: new
  - Story: S14.18
- **Layer:** Infrastructure
  - Component: `RedisAccountLockoutProvider`, `AccountLockoutStorageException`, the lockout validators
  - Change: connection errors map to a fail-closed 503; Redis DSN with TLS and ACL user
  - Story: S14.16
- **Layer:** Infrastructure
  - Component: `RedriveDeadLetterCommand` (`app:messenger:redrive`)
  - Change: new
  - Story: S14.17

## 3. Relational schema (E33 design input, confirmed in S33.2)

Database `users` in the `pg` cluster, schema `public`, login `users` (per-service, NFR-15). Table and
column names are snake_case in the database; entity property names do not change. Timestamps are
`timestamptz` with microsecond precision (ODM stored millisecond UTC dates; the export tool truncates
to the millisecond and the verifier compares at millisecond precision).

- **Table (from):** `users` (User)
  - Primary key: `id uuid`
  - Columns and types: `email varchar(255)`, `normalized_email varchar(255) NOT NULL`, `initials varchar(255)`, `password varchar(255)`, `confirmed bool`, `two_factor_enabled bool`, `two_factor_secret text NULL`, `last_accepted_totp_timestep int8 NULL`, `has_password bool NULL` (null reads as true), `pending_email varchar(255) NULL`, `avatar_key varchar(255) NULL`, `email_change_seq
bigint NOT NULL DEFAULT 0` (the sequence of the latest e-mail change request or withdrawal, US-ADR-19)
  - Indexes and constraints: unique partial `uniq_users_normalized_email (normalized_email) WHERE normalized_email <> ''`; `idx_users_email (email)`; `idx_users_initials_id (initials, id)`; `idx_users_confirmed_id (confirmed, id)`
- **Table (from):** `auth_sessions`
  - Primary key: `id varchar(64)`
  - Columns and types: `user_id varchar(255)`, `ip_address varchar(64)`, `user_agent text`, `created_at`, `expires_at`, `revoked_at NULL`, `remember_me bool`
  - Indexes and constraints: `(user_id, revoked_at)`, `(expires_at)`, `(revoked_at)`
- **Table (from):** `auth_refresh_tokens`
  - Primary key: `id varchar(64)`
  - Columns and types: `session_id varchar(64)`, `user_id varchar(255) NULL` (new: copied from the owning session when the row is written, so the table has the user key that US-FR-19 asks for; NULL only for a legacy row whose session is gone, which can never be used), `token_hash char(64)`, `rotated_at NULL`, `grace_used bool`, `revoked_at NULL`, `expires_at`
  - Indexes and constraints: unique `(token_hash)`; `(session_id, revoked_at)`; `(user_id)`; `(expires_at)`
- **Table (from):** `password_reset_tokens`
  - Primary key: `token_value char(64)`
  - Columns and types: `user_id varchar(255)`, `expires_at`, `created_at`, `is_used bool`
  - Indexes and constraints: `(user_id)`, `(expires_at)`, `(created_at)`, `(user_id, is_used, expires_at)`
- **Table (from):** `pending_two_factor`
  - Primary key: `id varchar(64)`
  - Columns and types: `user_id varchar(255)`, `created_at`, `expires_at`, `remember_me bool`, `failed_attempts int4`
  - Indexes and constraints: `(user_id)`, `(expires_at)` (for the cleanup scan)
- **Table (from):** `recovery_codes`
  - Primary key: `id varchar(64)`
  - Columns and types: `user_id varchar(255)`, `code_hash text`, `used_at NULL`
  - Indexes and constraints: `(user_id, used_at)`, `(used_at)`
- **Table (from):** `social_identities`
  - Primary key: `id varchar(64)`
  - Columns and types: `provider varchar(32)`, `provider_id varchar(255)`, `user_id varchar(255)`, `created_at`, `last_used_at`
  - Indexes and constraints: unique `(provider, provider_id)`; unique `(user_id, provider)`; `(user_id)` (redundant with the unique pair prefix; dropped if S33.2 review agrees)
- **Table (from):** `email_change_requests` (EmailChangeRequest)
  - Primary key: `confirmation_token_hash char(64)`
  - Columns and types: `cancellation_token_hash char(64)`, `request_seq bigint NOT NULL DEFAULT 0` (the `sequence` of the event that wrote the row; 0 for a legacy or imported row), `user_id varchar(255)`, `old_email varchar(255)`, `new_email varchar(255)`, `expires_at`, `created_at`
  - Indexes and constraints: unique `(cancellation_token_hash)`; unique `(user_id)` (one pending request per user, a newer event replaces the older by delete then insert, an older one is skipped by the stale-event rule of US-ADR-19); `(expires_at)`
- **Table (from):** `passkey_challenges` (PasskeyChallenge)
  - Primary key: `id varchar(64)`
  - Columns and types: `purpose varchar(32)`, `challenge text`, `options text`, `created_at`, `expires_at`, `email varchar(255) NULL`, `initials varchar(255) NULL`, `display_name varchar(255) NULL`, `user_id varchar(255) NULL`, `remember_me bool`, `consumed_at NULL`
  - Indexes and constraints: `(user_id, purpose)` (reordered from the ODM `(purpose, user_id)` so `user_id` leads, US-NFR-13; S33.2 confirms the query); `(expires_at)` (cleanup scan, replaces the TTL index)
- **Table (from):** `passkey_credentials` (PasskeyCredential)
  - Primary key: `id varchar(64)`
  - Columns and types: `user_id varchar(255)`, `credential_id varchar(1400)`, `credential_record text`, `label varchar(255)`, `created_at`, `last_used_at NULL`
  - Indexes and constraints: unique `(credential_id)`; `(user_id)`
- **Table (from):** `social_identity_unlinks` (UnlinkedSocialIdentity)
  - Primary key: `id varchar(64)`
  - Columns and types: `provider varchar(32)`, `provider_id varchar(255)`, `user_id varchar(255)`, `unlinked_at`
  - Indexes and constraints: unique `(user_id, provider, provider_id)` (one tombstone per user and provider account)
- **Table (from):** `oauth2_clients` (Client, superclass fields flattened)
  - Primary key: `identifier varchar(32)`
  - Columns and types: `name`, `secret NULL`, `redirect_uris jsonb NULL`, `grants jsonb NULL`, `scopes jsonb NULL`, `active bool`, `allow_plain_text_pkce bool`
  - Indexes and constraints: `(active)`
- **Table (from):** `oauth2_access_tokens`
  - Primary key: `identifier varchar(80)`
  - Columns and types: `expiry`, `user_identifier varchar(255) NULL`, `revoked bool`, `scopes jsonb NULL`, `client varchar(32) NOT NULL`
  - Indexes and constraints: no foreign key on `client` (`US-ADR-2`, OQ-7 option A, no cascade); `(expiry)`, `(user_identifier)`, `(client)`
- **Table (from):** `oauth2_authorization_codes`
  - Primary key: `identifier varchar(80)`
  - Columns and types: same shape as access tokens
  - Indexes and constraints: same indexes, no foreign key on `client`
- **Table (from):** `oauth2_refresh_tokens`
  - Primary key: `identifier varchar(80)`
  - Columns and types: `expiry`, `revoked bool`, `access_token varchar(80) NULL`
  - Indexes and constraints: FK `access_token -> oauth2_access_tokens(identifier) ON DELETE SET NULL`; `(expiry)`, `(access_token)`

Plus migration-owned tables: `doctrine_migration_versions`, the outbox table `outbox_messages` (wired by a migration in S14.3) and the
idempotency table `processed_messages` (wired by a migration in S14.2) (shapes defined by the php-service-template package in E13) and the mail-delivery record `mail_deliveries` of US-ADR-9 (owned by this repository,
created by a migration in S14.2).

Column widths are initial values; S33.2 confirms them against factories, fixtures and the A1 inventory
(for example `user_id` must accept service-principal subjects used by integration tests, which are not
UUIDs, so it stays `varchar`). The 15 document tables above are the 15 collections of the ODM mapping (the four new ones are `email_change_requests`, `passkey_challenges`, `passkey_credentials`, `social_identity_unlinks`). Every table that holds per-user data carries `user_id` (or `user_identifier`) as an indexed column, the distribution key a later shard split would use; the
OAuth client registry is global reference data, and `outbox_messages` and `mail_deliveries` are keyed by event id (`mail_deliveries` also carries `user_id varchar(255) NOT NULL`, the owner of the mail, written for every kind, because every mail row belongs to a known user: the confirmation, the password reset, the e-mail change and the security notices; no kind lacks a user,
since an unknown reset account writes no row. It has a plain btree index and is the distribution key, the lookup for the erasure by `UserDeletedMailRecordsSubscriber` and the key a later export would use). Two recorded points on the token tables: `auth_refresh_tokens` gets its own `user_id` (a first-party
refresh token has no user column in the ODM document, only `session_id`), filled by the repository from the session and by the export from `auth_sessions.user_id`;
the OAuth tables are keyed by `user_identifier`, which is the user's e-mail, not the id (access tokens and codes), and `oauth2_refresh_tokens` has no user column at all (the League model keeps the user only in the encrypted payload). That is a justified exception to the id-keyed rule of US-FR-19, because those rows are short-lived, reached through the access token or the
client, and are user-bound ambiguous rows that the A1-false export excludes (US-ADR-14, category (d)); T33.2.4 records it. `confirmation_intent_heads` is keyed by `user_id` (the primary key, one row per user, never purged, removed with the user by `UserDeletedMailRecordsSubscriber` on a delete). No customer-tenant key exists on any table (US-NFR-13).

### 3.1 Type mapping

| ODM type                                              | ORM type                                                                                                                                                                    | Notes                                                                                                                                       |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `domain_uuid`                                         | `domain_uuid` DBAL type, SQL declaration `UUID` (platform `guid`)                                                                                                           | `convertToPHPValue` returns `Uuid`; malformed input throws and the repository maps lookups by an invalid id to "not found", pinned in S33.1 |
| `oauth2_scope`, `oauth2_grant`, `oauth2_redirect_uri` | DBAL types over `jsonb` (list of strings)                                                                                                                                   | `ClientManager::list` filters use `jsonb @>` through a native query (the DQL has no containment operator); tables are tiny, no GIN index    |
| `oauth_provider`                                      | DBAL type over `varchar(32)`                                                                                                                                                |                                                                                                                                             |
| `string`, `boolean`, `int`                            | `string`, `boolean`, `integer`/`bigint`                                                                                                                                     | `last_accepted_totp_timestep` is `bigint` (TOTP time step fits int4 until 2106; bigint kept for parity with ODM int64)                      |
| `date_immutable`, `date`                              | `datetimetz_immutable`                                                                                                                                                      | League `expiry` accepts any `DateTimeInterface`                                                                                             |
| `reference-one store-as=id`                           | `ManyToOne` with join column (FK); the OAuth client reference of access tokens and authorization codes is a plain column with no FK (no `ManyToOne` FK generated, US-ADR-2) | cascade rules above                                                                                                                         |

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
client-to-token and client-to-code references (`oauth2_access_tokens.client`,
`oauth2_authorization_codes.client`) get no foreign key and no cascade; only the refresh token to access token
reference keeps its foreign key with `ON DELETE SET NULL`. The owner decided OQ-7 on 2026-12-06, option A: no cascade. `ClientManager::remove` deletes no tokens explicitly; tokens of a removed client are removed only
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
| `send-email`                 | retired: no topic and no consumer group; all application mail goes through `mail_deliveries` and the mail relay (US-ADR-9), and the legacy SQS queue is drained at cutover (T14.11.1)                                                                         | none                                                                                                   |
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
`published_at` update publishes the row again. A duplicate carries the same `event_id` (UUID v7) and the same `event_type` (the event class of the envelope), and every consumer deduplicates by that pair (see Event identity below). The relay producer sets `enable.idempotence=true` to remove duplicates caused
by producer retries; this narrows the duplicate window but does not make publication exactly-once. `PasswordResetRequestedEvent`, `PasswordResetEmailSentEvent` and `ConfirmationEmailSentEvent` (`src/User/Domain/Event/`) carry a plaintext token today (`token` in the first, `tokenValue` in the other two); under this plan they drop it (they carry the user id and the token id), so
no outbox row, topic message or dead-letter entry holds a raw token, and they flow through the outbox and `user.events.v1` like any other event (US-ADR-9); the outbox row is built from the token-free event, so there is no token to filter out of it. `RequestPasswordResetCommandHandler` records `PasswordResetEmailSentEvent` through the `PasswordResetEmail` aggregate
(`send($eventID)`, with the token-free payload) in its own transaction together with the token save and
the mail intent, and the event's id is the intent's `event_id`; `PasswordResetRequestedEventSubscriber`, `SendPasswordResetEmailCommandHandler`, `SendPasswordResetEmailCommand`, its factory and its interface, and `PasswordResetEmailSentEventSubscriber` (whose only other work is a log line, which moves to the relay mark) are removed, and `ConfirmationEmailSentEventSubscriber`
loses the mail send, its currency check (extended to every token kind: an intent whose token is gone, replaced, used or expired ends `skipped` and is not sent, step 2 of US-ADR-9) moving to the relay and the fast path and its log line to the relay mark. `UserConfirmedEvent.tokenValue` is the SHA-256 digest of the token and
`EmailChangeRequestedEvent` carries no token, so neither adds a store.
Idempotency of transactional effects: the E13 middleware records `(consumer, event_id, event_type)` in
`processed_messages` inside the handler's transaction, so a redelivered message changes the database once.

Atomicity window before S33.4: S14.2 can merge before S33.4 (wave 3 against wave 4), and until then `processed_messages` commits in PostgreSQL while aggregate effects are still written to MongoDB, so the marker and the effect are not one transaction. The window is bounded: it ends when S33.4 merges (S14.3 waits for both); no production switch happens inside it (S14.13 needs
S33.10 through S14.9); inside it the handlers keep today's at-least-once behaviour, so a crash between the two writes repeats the effect exactly as it does today and never does worse; and the aggregate-effect double-delivery cases of T14.2.6 run once S33.4 has merged, while the mail-claim and PostgreSQL-effect cases run at S14.2.

Event identity: one command can publish several events under one `event_id`. `ConfirmEmailChangeCommandHandler`
generates a single id and passes it to the e-mail change event, the user update event and the session revocation
event (`src/User/Application/CommandHandler/ConfirmEmailChangeCommandHandler.php`, `completeChange`), and
`DomainEventEnvelopeFactory` copies it into the envelope. `event_id` alone is therefore not a delivery identity: a
consumer that deduplicated by it would skip the second and third event. The identity of a delivery is the pair
`(event_id, event_type)`, with `event_type` the event class of the envelope. The outbox row, `processed_messages`,
`mail_deliveries` (which adds the `subscriber` and the `message_role` below), the redrive (US-ADR-19) and the audit line all use the pair. The Message-ID is `sha256(event_id . event_type . subscriber . message_role)` (US-ADR-9). Wherever this
document or the plan says "deduplicate by `event_id`" it means the pair. Tests: all three events of that command
are processed, and a redelivery of each is suppressed.

E-mail is not transactional with the database, and a deterministic message id alone does not make SMTP delivery idempotent: a crash between `send()` and the commit of `processed_messages` would send the mail a second time, and a mail sent from a transaction that later rolls back would carry a token that was never stored. Subscribers with non-transactional effects therefore
write a durable mail intent in the same transaction as their token state and send only from the committed intent. The record is the table `mail_deliveries` (`id` (`bigint GENERATED ALWAYS AS IDENTITY`, unique; inserts omit it, a plain DBAL insert or an ORM mapping with `insertable: false` and `generated: INSERT`, because the database assigns it), `event_id`, `event_type`,
`subscriber`, `message_role`, `status` in `pending`, `claimed`, `sent`, `skipped` or `failed`, `payload`,
`token_hash` (the SHA-256 digest of the token the mail carries, set at the intent insert for every
mail that carries a token and NULL for a security notice that carries none), `lease_token`, `lease_expires_at`, `attempts`, `next_attempt_at`, `created_at`, `sent_at`, `user_id` (`varchar(255) NOT NULL`, the owner of the mail, set for every kind that has a user, which is every kind), `failed_reason` (`permanent_rejection`, `message_rejected`, `max_attempts`, `lease_expired` or
`rcpt_breaker_exhausted`),
`failed_at` (both set only when the row ends `failed`) and `acknowledged_at` (nullable, set by `app:acknowledge-mail-failures`), a partial index on `created_at` where `status IN
('pending','claimed','skipped') AND token_hash IS NOT NULL` for the purge of token mail, a partial index on
`sent_at` where `status = 'sent'` for the retention purge, a partial index on `failed_at` where `status = 'failed'` for the retention of failed rows, a partial index on `failed_at` where `status = 'failed' AND acknowledged_at IS NULL` for the unacknowledged count, a partial index on `created_at` where `status = 'failed' AND failed_reason = 'rcpt_breaker_exhausted' AND
acknowledged_at IS NULL AND payload IS NOT NULL AND token_hash IS NOT NULL` for the payload clear of the purge, and a plain index on `user_id` for the per-user lookup of erasure and export) with a unique key on
`(event_id, event_type, subscriber, message_role)`. `message_role` is a stable key of the message inside the subscriber, never an e-mail address: one subscriber can send several mails for one event, and `EmailChangeRequestedEventSubscriber` sends a confirmation to the new address (role `confirm_new_address`) and a notice with a cancellation link to the old one (role `notice_old_address`)
(`src/User/Application/EventSubscriber/EmailChangeRequestedEventSubscriber.php`), which would otherwise share one key, so the first `sent` would suppress the second. A subscriber with one mail uses the role `default`. `payload` is everything `EmailFactory::create()` needs to rebuild the mail (`src/User/Infrastructure/Factory/EmailFactory.php`: the recipient address, the
subject, the body with its link, the template name and the template context `additionalContext`, which the callers fill with the link and the raw token, for example `token` and `resetUrl`, `confirmationUrl`), so it holds a raw token and an address, also inside the context, and the mail is rendered at send time from the decrypted payload: it is stored encrypted with
the same AES-256-GCM scheme as the 2FA secret, through a separate encryptor service (`MailPayloadEncryptor`, in `src/Shared/Infrastructure/Adapter`) with its own key `MAIL_PAYLOAD_ENCRYPTION_KEY` read from the mounted Secret (US-FR-4 and US-NFR-11), so a stored pending payload is never readable in plaintext, and it is never logged (US-NFR-8). `TWO_FACTOR_ENCRYPTION_KEY` and the
format of the 2FA ciphertext stay unchanged, because the same key encrypts every user's TOTP secret, which never drains, so that key is never swapped for the sake of the mail. The mail payload key can rotate: the ciphertext carries a key-id prefix (`<id>:<base64>`), `MAIL_PAYLOAD_ENCRYPTION_KEY_ID` (default `k1`) names the current key, and the optional
`MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS` with `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS_ID` is kept until the pending payloads written under it are drained, all defined in `.env`, `.env.test` and the chart (the keys as Secret references, the ids as non-secret `env`). The table is new, so a payload without a prefix cannot occur. The rotation takes two rolls: first deploy the new key
as `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS` with its id as `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS_ID`, leaving the current key and id as they are, and roll every pod, so that every pod can decrypt under the new id before any pod writes under it; then switch `MAIL_PAYLOAD_ENCRYPTION_KEY_ID` and the current key to the new key, keep the old one as previous, and roll again; then wait
until `SELECT count(*) FROM mail_deliveries WHERE payload LIKE '<old id>:%'` returns zero (the rows are sent, skipped, failed or purged within the longest token lifetime, and a token-free notice ends `sent` or `failed` through the retry cap), then remove the previous key; an unacknowledged `rcpt_breaker_exhausted` row keeps its payload and blocks that drain, a token-mail row
until the purge clears it after the longest token lifetime and a token-free notice until it is
acknowledged or requeued, so the runbook acknowledges or requeues those rows first. A relay start-up check and the readiness check fail when a
row with a non-NULL payload carries a key id for which no key is configured, so the previous key cannot be removed early; a payload that cannot be decrypted is a relay-wide failure (`class` `decrypt`) that keeps the row pending, never `failed`. `EncryptPlaintextTwoFactorSecretsBackfiller::isEncrypted` only calls `TwoFactorSecretEncryptor::decrypt` and is unaffected. This
payload is the one place where a raw token is stored (the reset token table and the Valkey confirmation store keep only
the hash, as `PasswordResetToken` does today, because the mail must carry the raw token until it is sent): a bounded exception to the hashed-token rule of US-NFR-11, limited to this encrypted column, cleared at the mark and purged by `created_at`, or kept on an unacknowledged `rcpt_breaker_exhausted` row at most until the longest token lifetime, after which the purge clears it
(the row stays for the gauge and the alert; `--requeue` refuses a row whose payload is already NULL and tells the operator to acknowledge it instead, a token-mail row requeued earlier ends `skipped` by the currency check once its token is gone, and a token-free notice, which carries no token, stays requeueable until acknowledged); the residual risk is that anyone holding the mail payload key and
read access to a pending row can recover a live token until the send or the
purge. It is set to NULL when the row is marked `sent`, and a `pending` or `claimed` row with a `token_hash` that the relay could not send before the longest lifetime of the tokens its mail carries is deleted by the purge of T14.2.3, selected by `created_at` (a third cleanup command run by the existing cleanup CronJob of T33.7.2), because the mail is useless once its token has
expired. The same purge sets `payload` to NULL on an unacknowledged `rcpt_breaker_exhausted` row with a `token_hash` once `created_at` is older than that lifetime and leaves the row for the gauge and the alert. A token-free security notice (the mails of `PasswordChangedEventSubscriber`, `EmailChangedEventSubscriber`, `PasswordResetConfirmedEventSubscriber` and the OAuth
`SocialIdentityNotificationSubscriber` (its linked and unlinked subclasses, whose mail carries only translated text with the provider name), which carry no link and no token) has `token_hash` NULL: it is never
skipped (except when the user no longer exists) or purged while unsent, it retries with backoff until it is sent or ends `failed` (step 3), and only `failed` ends it unsent; the `user_service_mail_delivery_oldest_due_age_seconds` alert covers it while it waits, and once `sent` or `failed` it follows the 30-day retention (`sent_at` or `failed_at`). Its subscriber writes only
its `pending` row, in the transaction of
its message, with no token state.

0. Intent, inside the transaction of the writer. The raw confirmation token is generated by `ConfirmationTokenFactory` (`create`, or `rotate` on a resend), which `UserRegisteredEventSubscriber` calls for a registration and `ResendEmailProcessor` and `ResendEmailMutationResolver` call for a resend; it travels only in memory, inside the `ConfirmationEmail` of the synchronous
   `SendConfirmationEmailCommand` (routed to no transport), to `SendConfirmationEmailCommandHandler`, which builds the payload and saves the hashed token. The writers are the command handlers that create or save the token, `RequestPasswordResetCommandHandler` (it creates the reset token with `tokenFactory->create` and saves it with `tokenRepository->save`) and
   `SendConfirmationEmailCommandHandler` (it saves the confirmation token), and, for the e-mail change,
   `EmailChangeRequestedEventSubscriber`, which creates its own tokens. For a command-handler writer, `event_id` and `event_type` are those of the event it publishes, with an id minted fresh on each attempt (`uuidFactory->create()`), and `subscriber` is the writer's class name. The writer looks for rows of `(event_id, event_type, subscriber)`: for a command-handler writer this
   lookup is a no-op, because the id is new on every attempt, and recovery relies on the transaction plus the relay; for a subscriber writer (the e-mail change) the id is the event's, so existing rows mean that an earlier attempt committed them together with their tokens, and it reuses them and never regenerates a token. If none exist, it creates the token state and one `pending`
   row per message with its `payload`, its `user_id`, its `token_hash` (NULL for a notice with no token), `attempts = 0`, `next_attempt_at` set to the commit time and `created_at` set to the same time and never changed. The token stores differ, so the rule is stated per token kind. The reset token (`password_reset_tokens`, saved with `tokenRepository->save`) and the e-mail change request
   (`email_change_requests`: `deleteByUserId` and the new request with the token hashes) are PostgreSQL tables: their write and the intent rows are one transaction, the `doctrine_transaction` of the message for a writer that runs in a message handler or a transaction of the writer's own for a request-time writer (there is no message transaction in a request), so they commit
   together or not at all. The confirmation token lives in Valkey (`RedisTokenRepository`, a hashed key with a 24 h TTL), which no PostgreSQL transaction covers, so the writer writes its digest first (the retain-until-replaced rule below) and then runs the PostgreSQL transaction that inserts the intent with its `token_hash`: if the digest write fails nothing is written and no mail goes out; if the
   PostgreSQL commit fails after the first save of a registration, the token is orphaned in Valkey, expires harmlessly with its TTL and no mail goes out. The registration writer follows the same rule as a resend, because the user row commits before `UserRegisteredEvent` is handled and a resend needs only that row, so a resend can commit and mail before a delayed registration writer
   runs. A writer must not kill the link of the earlier mail when its own commit fails. The rule is retain until replaced: every confirmation writer writes the digest key of the new token before the transaction
   (`RedisTokenRepository::saveDigest()`; the writer checks that the write returned success and aborts without opening the transaction otherwise, because `save()` used to ignore the per-key results) and writes the owner key only after the transaction commits (`saveOwner()`, best effort and conditional: it writes only while the committed head, read by primary key, still names
   this token, which narrows but does not close the window in which a delayed write of an older commit rewrites the owner key; the head rule below makes such a key harmless), and it does not delete the digest key of the previous
   token (the registration and resend paths stop calling `deleteSupersededTokenValue` before the commit). A failed commit therefore never touches the owner key, and the earlier link keeps resolving by its digest and, because the head still names it, as the current token. A mailed link stays valid until a newer intent commits. The residual is that a save which commits later supersedes an
   earlier committed one: save A,
   save B, commit and mail B, then commit A makes A the head, so the link of B is rejected and the user can request another resend.
   If `saveOwner()` fails, is skipped as stale or lands late after a newer commit, the owner key may still name an older token; that changes nothing for validity, because the head is authoritative once it exists (rule below), so a late owner write can never make a superseded link
   valid. A failed owner write is logged and counted
   in the new counter `user_service_confirmation_owner_write_failures_total`, so a Valkey fault is visible. A delayed `saveOwner()` that lands after the user's delete and recreates the owner key validates nothing: the head check is not atomic with the delete of the subscriber, but no consumer accepts a token without its user. The relay and the fast path read the user by
   primary key and end the row `skipped` for a missing user (step 2), and the confirmation (`ConfirmUserCommandHandler`) loads the user through `GetUserQueryHandler`, which fails with not found for a deleted user (user ids are never reused). The stray owner key is inert and expires with its 24 h TTL, so no extra fence is added. The Redis repository does not read PostgreSQL.
   A confirmation link is valid when the token found by its digest is unused and unexpired and is the token whose `token_hash` is on the head (the latest committed confirmation intent) of that user; the owner-current token (`findByUserId`) decides only for a user with no head row, that is a token mailed before S14.2; the application-level `ConfirmationTokenCurrencyValidator`
   decides it for the confirmation lookup and for the relay. The latest committed
   intent of a user is kept in a head table, `confirmation_intent_heads` (`user_id varchar(255) PRIMARY KEY`, `latest_intent_id bigint NOT NULL`, `token_hash` NOT NULL), created in the T14.2.3 migration, because the bundle forbids advisory locks behind the Pooler (`make pg-pooler-check`).
   In the confirmation intent transaction the writer first reads the old head, `SELECT latest_intent_id, token_hash FROM confirmation_intent_heads WHERE user_id = :u FOR UPDATE` (absent on a first registration), which serialises the resends of one user on that row, then inserts the intent row (the identity `id` is assigned by the database), then upserts the head with `INSERT
... ON CONFLICT (user_id) DO UPDATE SET latest_intent_id = :id, token_hash = :hash`.
   Every intent writer first reads the user row with `SELECT 1 FROM users WHERE id = :u FOR KEY SHARE` inside its transaction and skips a user that no longer exists (no token state, no head, no intent); the rule covers the token-free notice writers (for example the subscriber of `PasswordChangedEvent`) as well as the token writers, and the redrive path, so an event redriven
   from the dead letters after the user's delete writes no row; a delete that commits later waits for the writer (`FOR KEY SHARE` conflicts only with `DELETE` and key updates, so ordinary user updates are not blocked), so the subscriber's delete below sees the writer's rows. This is the primary mechanism against an orphan head row; exception: `EmailChangeRequestedEventSubscriber` takes
   the user row `FOR NO KEY UPDATE` instead; it still makes a delete wait and still skips a user that no longer exists (the locking read returns no row once the delete has committed), it briefly blocks plain updates of that one user for its short writer transaction, and the lock order stays user row first. The cleanup
   command also deletes `confirmation_intent_heads` rows whose user is gone, as a safety net only. The lock order is fixed: the writer locks the user row (`FOR KEY SHARE`), then the head row, and only then inserts a delivery row, and the relay only reads the head, by primary key, without a lock, so the two cannot deadlock. `latest_intent_id` has no foreign key to `mail_deliveries`, because the
   purge deletes delivery rows and the validator uses the head's `token_hash`, never the delivery row. When no head row
   exists yet, a registration and an immediate resend can both insert: the `FOR UPDATE` read locks nothing, both transactions insert their intent, the primary key serialises the two upserts and the later commit wins the head, so the earlier link is rejected from the moment the head names the later token. Tokens mailed before S14.2 have no head row, so they are valid as
   owner-current until the first committed intent creates the head; a failed resend commit leaves the owner key untouched, so such a link survives it, and a successful resend supersedes it as intended. The latest committed intent is the head, read by primary key through
   `findLatestConfirmationTokenHash(string $userId): ?string` of the User Domain port `ConfirmationIntentHeadRepositoryInterface`, on which the
   validator depends; the head of a rolled-back transaction never exists. On a user delete, `DeleteUserCommandHandler` already records `UserDeletedEvent`, and the new subscriber `UserDeletedMailRecordsSubscriber` (next to the existing `UserDeletedCacheInvalidationSubscriber`, retryable and idempotent) depends only on ports:
   `ConfirmationIntentHeadRepositoryInterface::deleteByUserId(string $userId): void` `MailDeliveryRepositoryInterface::deleteByUserIdExceptUnacknowledgedFailures(string $userId): void` and `MailDeliveryRepositoryInterface::clearPayloadsOfUnacknowledgedRcptBreakerExhaustedByUserId(string $userId): void`. It deletes the user's `confirmation_intent_heads` row and every
   `mail_deliveries` row of the user except an unacknowledged `failed` row, which it keeps: a failed row has `payload = NULL` except an `rcpt_breaker_exhausted` row, whose kept payload the subscriber clears, so an unacknowledged failed row of a deleted user holds only its user id and metadata, no payload, until `app:acknowledge-mail-failures`
   acknowledges it and the purge removes it as usual, so a pending mail of a deleted user is dropped and no failure goes unseen. Its deletes do not touch `user_service_mail_deliveries_purged_total`.
   Registration against resend: resend B commits and mails first, then the delayed registration writer A fails its commit. A wrote only its digest key, so B's digest key and owner key stay, B stays the head and its link resolves; A's digest key is an orphan that expires with its TTL and is not the head.
   The resend throttle follows the head too. Both resend paths, the REST `ResendEmailProcessor` and the GraphQL `ResendEmailMutationResolver`, no longer read `findByUserId` first, whose owner key can be stale after a failed `saveOwner()`: each reads the head hash and loads that token with `findByHash`, and `rotate()` copies `timesSent` and `allowedToSendAfter` from it, so a failed owner
   write of B cannot let a later resend pass before B's cooldown ends. With no head
   row, or a head whose digest key expired, it falls back to `findByUserId`, and with neither it creates a token.
   The superseded key is the `token_hash` of the old head read under that lock; after the commit the writer deletes that digest key, best effort, but never the digest of the new head (the head is authoritative, so a stale owner key does not protect an older digest, and a leftover key is rejected by the rule above and expires with its TTL).
   A failed commit, two concurrent resends whose commits both fail, resends whose commits come out of their save order and a Valkey error after the failed commit therefore never invalidate the link on the latest committed intent, which always stays valid (the stated residual excepted: save A, save B, commit and mail B, commit A lets the later commit supersede the mailed link
   of B), and no restore step, no `PTTL` read and no Lua script exist: the token of a failed resend was never
   mailed and nobody holds it. Confirming a link costs one PostgreSQL read of the head row by primary key.
   When the commit fails the writer returns the error so the client may retry once the rate limit allows; a token that vanishes or is replaced after the commit is caught by the currency check of step 2 and its row ends `skipped`. Nothing is sent from this step. Request-time writers (`RequestPasswordResetCommandHandler`, and
   `SendConfirmationEmailCommandHandler` on the resend paths `ResendEmailProcessor` and `ResendEmailMutationResolver`, which dispatch `SendConfirmationEmailCommand` in a request) skip the fast path and leave the send to
   the mail relay, so no SMTP latency enters the response of the uniform 204 of the reset request. That alone does not make the timing independent of whether the account exists (CWE-208): an unknown account returns without a database write, while a known account saves the reset token and commits an intent row. A dummy equivalent transaction is not used (it would meet the
   foreign key and unique constraints of the real rows). Both branches instead wait until a fixed minimum response time, `PASSWORD_RESET_MIN_RESPONSE_MS` (a non-secret setting in `.env`, `.env.test` and the chart `env`), set above the p99 of the known-account path, has passed before they answer. The residual is the tail of the known-account path above its p99, and the gateway
   rate limit stays as the outer bound on probing. The acceptance test takes N = 200 requests per branch and asserts that every response is at least the floor, that the absolute difference of the medians is below 5 ms and that a two-sample Kolmogorov-Smirnov test gives p > 0.01; it runs in a non-blocking nightly job.
1. Claim from the committed intent, after the handler transaction has committed (the handler's fast path and the relay use the same statements): `UPDATE mail_deliveries SET status = 'claimed', lease_token = :new, lease_expires_at = :new_expiry WHERE event_id = :e AND event_type = :t AND subscriber = :s AND message_role = :r AND status = 'pending' AND next_attempt_at <= now()`.
   One row updated means the claim is won. Zero rows on the fast path means the row is already `sent`, held under a live lease, lost in a claim race or not yet due: the handler acknowledges the message and leaves the row to its current holder or to the relay, and it neither fails nor retries the message. The relay takes over an expired `claimed` row by `UPDATE mail_deliveries
SET lease_token = :new, lease_expires_at = :new_expiry, attempts = attempts + 1 WHERE event_id = :e AND event_type = :t AND subscriber = :s AND message_role = :r AND status = 'claimed' AND lease_expires_at < now() AND attempts + 1 < :max` (one row: taken over and counted as an attempt, without a backoff; zero rows: lost the race, skip it). If the takeover would make `attempts`
   reach `MAIL_DELIVERY_MAX_ATTEMPTS` (the predicate `attempts + 1 < :max` fails on a row that is still expired), the relay runs the failed `UPDATE` of step 3 instead, with `reason` `lease_expired`, the predicate `status = 'claimed' AND lease_expires_at < now() AND attempts + 1 >= :max` in place of the lease token (the exact complement of the takeover on an expired `claimed` row, so the
   relay runs the takeover and then this `UPDATE` with no read in between, and a takeover lost to a race or to a lease that is not yet expired updates zero rows in both) and `lease_token = NULL` and `failed_reason = 'lease_expired'` in its `SET`, so the stale holder's late mark or release (fenced by
   `status = 'claimed' AND lease_token = :token`) updates zero rows and records the existing fencing metric, as after a takeover, and a send that crashes, runs out of memory or hangs past the lease cannot loop forever.
   The claim, the takeover, the mark and the release each run and commit in their own short transaction on a separate connection,
   after the handler transaction and never inside it. Relay rules: the lease is longer than the worst-case send time (the SMTP timeout of US-FR-3 plus a margin); a release sets `status = 'pending'`, `attempts = attempts + 1` and `next_attempt_at = now() + backoff(attempts + 1)`, evaluated on the old row, where `backoff(n) = min(base * 2^(n-1), cap)` for `n >= 1` (`base` and `cap`
   are configured, `cap` well below the shortest token lifetime), so the first release waits `backoff(1) = base` and each later one doubles until the cap; the relay polls `pending` rows with `next_attempt_at <= now()` and expired `claimed` rows; a takeover is not a backoff wait: it sets `attempts = attempts + 1` and the taker sends again at once. `MAIL_DELIVERY_MAX_ATTEMPTS` and
   the backoff `base` and `cap` (`MAIL_DELIVERY_BACKOFF_BASE_SECONDS`, `MAIL_DELIVERY_BACKOFF_CAP_SECONDS`) are non-secret environment variables, with defaults in `.env` and `.env.test` and the chart value `env` rendered into the ConfigMap (T14.7.2), read as `config/services.yaml` parameters like the other settings. Each rule is asserted by a test in T14.2.6.
2. Check currency, then send. For a row with a `token_hash`, the fast path and the relay first ask the store that the `subscriber` and the `message_role` name, by that digest: `SendConfirmationEmailCommandHandler` (role `default`) the Valkey confirmation store (`RedisTokenRepository` keys tokens by their SHA-256 digest, so a token absent from it was replaced by a resend or its
   TTL ran out). A resend retains the previous digest key until its intent commits, and two concurrent resends can leave two digest keys, so a digest alone does not make a token current. The fast path, the relay and the confirmation link itself (`find()`) apply the same rule: the token found by digest is current only when its `token_hash` is on the head of its owner (the
   latest committed confirmation intent, see step 0) or, for an owner with no head row, when it is owner-current (`findByUserId` of its owner
   returns the same digest), and a token that is neither ends the row `skipped`, with the unused and expiry checks kept; `RequestPasswordResetCommandHandler` (role `default`) `password_reset_tokens` by `token_value`; `EmailChangeRequestedEventSubscriber` with the role
   `confirm_new_address`
   `email_change_requests` by `confirmation_token_hash` and with
   the role `notice_old_address` by `cancellation_token_hash`. A token is current only when its store returns it, it is unused
   (`is_used` is false for a reset token) and the store's own expiry has not passed (the Valkey TTL, `PasswordResetToken::isExpired()` on `expires_at`, `EmailChangeRequest::isExpired()` on `expires_at`). For every row, token-free notices included, the relay and the fast path also read the user by primary key, and a user that no longer exists is not current: the row ends
   `skipped` with `payload` NULL, so mail does not reach a deleted user in the gap before the subscriber's delete runs; the residual is that a row already `claimed` and mid-send still goes out. A token that is gone, superseded, used or expired turns the row into the terminal status `skipped` by `UPDATE mail_deliveries SET status = 'skipped', payload = NULL WHERE event_id
= :e AND event_type = :t AND subscriber = :s AND message_role = :r AND status = 'claimed' AND lease_token = :token`, with `sent_at` left NULL, and logs `Skipped a confirmation e-mail whose token is no longer current` (the same line with `password reset` or `e-mail change` for the other kinds); nothing is sent. Otherwise send the `payload` of the claimed row over SMTP directly
   (the mail
   decision above, `MAILER_DSN` of US-FR-9, with the SMTP timeout of US-FR-3, called through the Symfony Mailer `TransportInterface` or a mailer built without a message bus, because `MailerInterface::send()` with Messenger routing would dispatch `SendEmailMessage` onto `user.mail.v1`; called by the fast path or
   the relay, never through `send-email` or `user.mail.v1`, so no queue, topic, retry record or dead-letter entry ever holds the rendered mail or its token) with the deterministic header `Message-ID: <sha256(event_id . event_type . subscriber .
message_role)@user-service>`, the same on every attempt.
3. Mark after send: `UPDATE mail_deliveries SET status = 'sent', sent_at = now(), payload = NULL WHERE event_id = :e AND event_type = :t AND subscriber = :s AND message_role = :r AND status = 'claimed' AND lease_token = :token`. The lease token together with `status = 'claimed'` is the fencing check, and the skip, the release and the failed `UPDATE` carry the same pair: a
   worker whose lease was taken over, or whose row the relay ended `failed` with `reason` `lease_expired`, updates zero rows and records the fencing metric, so a stale holder's late mark or release can never turn `failed` back into `sent` or `pending`. A send that fails before the provider accepts the mail releases
   the claim by `UPDATE mail_deliveries SET status = 'pending', lease_token = NULL, attempts = attempts + 1, next_attempt_at = now() + backoff(attempts + 1) WHERE event_id = :e AND event_type = :t AND subscriber = :s AND message_role = :r AND status = 'claimed' AND lease_token = :token`, so the relay sends the same committed intent after its backoff. A row of any kind,
   token-bearing or token-free, ends
   in the terminal status `failed` in four cases: the SMTP server returns a recipient-specific permanent rejection (a 550, 551 or 553 reply at the `RCPT TO` stage with an enhanced status `5.1.x`, or `5.2.1` or `5.2.2` by policy; `reason` `permanent_rejection`), or a per-message permanent rejection (defined below; `reason` `message_rejected`). Symfony Mailer exceptions carry
   the reply code but not the SMTP stage, so the relay sends through a subclass `StageTaggingEsmtpTransport extends
   EsmtpTransport` that overrides the public `executeCommand(string $command, array $codes)`, derives the stage from the command verb (AUTH, MAIL FROM, RCPT TO, DATA, or the end-of-data dot), and rethrows the `TransportException` tagged with that stage and the enhanced status parsed from the server reply; it is built by a custom transport factory registered for the `smtp`
   scheme, so authenticators that call `$client->executeCommand()` are tagged as AUTH too, and classifies on the pair of stage and enhanced status. A `5.7.x` reply at `RCPT TO` is relay-wide, not recipient-specific. A 5xx reply to `DATA` or to the end-of-data dot whose enhanced status is `5.2.3` (message length exceeds the limit), `5.3.4` (message too big) or `5.6.x` (content)
   is a per-message permanent rejection: it is
   not a verdict on the recipient, the circuit breaker does not count it, and the row ends `failed` at once with `reason` `message_rejected`. Any other 5xx at that stage (for example a 554 `5.7.1` at `DATA`) stays relay-wide and increments `user_service_mail_relay_errors_total` with `class` `config`. The accepted residual is that a deterministic per-message 5xx outside that
   list retries until a person intervenes, visible through that counter, which T14.15.1 alerts. The other two cases are a release that would make `attempts` reach `MAIL_DELIVERY_MAX_ATTEMPTS` (default 20, `reason` `max_attempts`) and a lease
   takeover that would (`reason` `lease_expired`, step 1). The release is then replaced by `UPDATE mail_deliveries SET status = 'failed', attempts = attempts + 1,
payload = NULL, failed_at = now(), failed_reason = :reason WHERE event_id = :e AND event_type = :t AND subscriber = :s AND message_role = :r AND status = 'claimed' AND lease_token = :token`, with `sent_at` left NULL; it logs `Gave up delivering an e-mail` with `event_id`, `subscriber`, `message_role` and the reason, never the address or the token, and increments
   `user_service_mail_deliveries_failed_total{subscriber,message_role,reason}` with `reason` `permanent_rejection`,
   `message_rejected`, `max_attempts`, `lease_expired` or `rcpt_breaker_exhausted`; the `attempts + 1` makes a `max_attempts` row store the configured maximum. The log line and the counter fire only when the `UPDATE` changes exactly one row, so two relays racing on one expired row give one failure and one increment. The counter is incremented after the commit, so a relay that
   crashes between the `failed` commit and the
   increment would miss it: the failed-delivery alert is therefore derived from durable state and not from the counter alone. Each relay pass exports the gauge `user_service_mail_deliveries_failed_unacknowledged{reason}`, the count of rows with `status = 'failed' AND acknowledged_at IS NULL` per `failed_reason` (read through the partial index on `failed_at` where `status =
   'failed' AND acknowledged_at IS NULL`), and the alert fires while any series is above 0, non-paging (`severity: ticket`) for `permanent_rejection` and `message_rejected` and paging for `max_attempts`, `lease_expired` and `rcpt_breaker_exhausted`, so a
   failure is never missed because it aged out of a window or because the relay was down for longer than any window. An operator clears it with the console command `app:acknowledge-mail-failures` (`--event-id` acknowledges every unacknowledged `failed` row of that event, all its message roles; `--message-role` is valid only with `--event-id` and narrows the match to the rows
   of that event and role, one per subscriber), which sets `acknowledged_at = now()` and `payload = NULL` on the matching unacknowledged `failed` rows (a plain acknowledgement clears a kept payload) and, with `--requeue` (valid only with `--event-id`, optionally with `--message-role`, and only for rows with `failed_reason = 'rcpt_breaker_exhausted'`), resets them instead to
   `pending` with `attempts = 0`, `next_attempt_at = now()`, the failure columns cleared and the payload kept (it refuses a row whose payload is NULL), and is documented in the runbook of T14.15.3; the purge never
   deletes a `failed` row with `acknowledged_at IS NULL`. The counter stays for dashboards and rates and is not alerted. A temporary 4xx reply keeps the release and the retry. A relay-wide failure is
   not a verdict on the recipient: an authentication or configuration reply (535, 530 or 534, or a 5xx not tied to one recipient, a `5.7.x` at `RCPT TO`), a TLS or connection error or a payload that cannot be decrypted never ends a row `failed` and never clears its `payload`, with one exception: a release to `rcpt_breaker` adds `attempts + 1`, so at the attempt cap it ends
   `failed` with the reason `rcpt_breaker_exhausted` (not `max_attempts`), keeps its encrypted payload (the failed `UPDATE` of that reason leaves `payload` as it is; the purge clears a token-mail payload after the longest token lifetime) and pages; once the relay-wide cause is fixed an operator runs `app:acknowledge-mail-failures --requeue`, a plain acknowledgement clears the
   payload, and the purge clears it as usual once the row is acknowledged.
   A circuit breaker guards against a relay-wide cause that looks recipient-specific: the relay counts the
   rows that ended `failed` with `failed_reason` `permanent_rejection` (a nullable column set by the failed `UPDATE` together with `failed_at`; the count uses the existing partial index on `failed_at`, so no new index is needed) whose `failed_at` lies in the last `MAIL_RELAY_RCPT_REJECTION_WINDOW_SECONDS` (default 600), across passes, and when that count (which already includes
   the rows this pass ended) would reach `MAIL_RELAY_RCPT_REJECTION_BREAKER` (default 5) it does not end the row but treats the rejection as relay-wide and stops the pass. Once tripped, the breaker stays open until a later `RCPT TO` is accepted, and while it is open every recipient rejection is released as relay-wide (`rcpt_breaker`) with `attempts + 1`, so a row that keeps
   meeting an open breaker ends `failed` with `rcpt_breaker_exhausted` at the cap (the paging alert, payload kept) instead of retrying forever when no `RCPT TO` is ever accepted, and so at most
   `MAIL_RELAY_RCPT_REJECTION_BREAKER − 1` rows can fail with `permanent_rejection` per window while `RCPT TO` acceptances continue elsewhere. Counting the failures of the window and committing the next terminal failure are not atomic across relay pods, so the relay classifies a recipient rejection inside one transaction that first takes `SELECT ... FROM mail_relay_state
   WHERE id = 1 FOR UPDATE`, then
   counts, then either commits the `failed` `UPDATE` or trips the breaker: the row lock serialises the decision across pods, and two pods rejecting concurrently never fail more than `MAIL_RELAY_RCPT_REJECTION_BREAKER − 1` rows with `permanent_rejection` per window. The lock order is fixed: no transaction may lock a delivery row before `mail_relay_state`, the classification
   transaction runs at READ
   COMMITTED, no SMTP I/O happens while the lock is held, and the release to `rcpt_breaker` after a trip runs in the same transaction. The open state is kept in the small table `mail_relay_state` (the single row `id = 1`, `CHECK (id = 1)`, inserted by the migration with
   both timestamps NULL; `rcpt_breaker_opened_at` and `last_rcpt_accepted_at`, the trip written in the classification transaction and the acceptance in its own short transaction by the
   relay), so it survives across passes and pods: the breaker is open while `rcpt_breaker_opened_at IS NOT NULL AND rcpt_breaker_opened_at > COALESCE(last_rcpt_accepted_at, '-infinity')`. The timestamps are event times, not commit times: the relay captures `:t = clock_timestamp()` from the database when a `RCPT TO` is accepted or the breaker trips and writes
   `last_rcpt_accepted_at = GREATEST(last_rcpt_accepted_at, :t)` or `rcpt_breaker_opened_at = GREATEST(rcpt_breaker_opened_at, :t)`, so a late commit of an older event cannot reorder them. A partial relay-wide cause, for example one provider blocklisting our address for one recipient domain while other `RCPT TO` replies are accepted, does not open the breaker; it is an accepted
   residual, mitigated by the failed-delivery alert and a per-recipient-domain panel on the dashboard (the domain only, never the address). A further accepted residual is the cost of the `attempts + 1` on a `rcpt_breaker` release: during an open breaker a mail gives up after about `MAIL_DELIVERY_MAX_ATTEMPTS` passes, and the paging `rcpt_breaker_exhausted` alert is the safety net. On
   the fast path a recipient-specific rejection at `RCPT TO` never ends the row: the handler releases it to `pending` without `attempts + 1` and with `next_attempt_at = now()`, and the relay classifies it inside a pass under the breaker. A
   relay-wide row is released to `pending` with `lease_token = NULL` and `next_attempt_at = now() + cap`, without `attempts + 1` for the classes `auth`, `config`, `connection` and `decrypt` (those wait for a fix and consume no attempt) and with `attempts + 1` for `rcpt_breaker`, so the mail goes out once the credentials or the configuration are fixed (a token mail still ends
   `skipped` or is purged when its token expires), and the relay increments `user_service_mail_relay_errors_total{class}` with `class` `auth`, `config`,
   `connection`, `decrypt` or `rcpt_breaker`, alerted by T14.15.1. With the existing backoff the 20
   attempts wait `backoff(1)` to `backoff(19)` in total, that is `base * (2^m - 1) + (19 - m) * cap` where `m` is the number of waits below `cap` (the exact formula holds when no takeover occurs; a takeover counts as an attempt without a backoff wait, so there are fewer waits, each at most `cap`, and the lease lengths of any takeovers come on top), and in every case at most `19 *
cap`.

Delivery does not depend on a redelivery: `processed_messages` (the E13 middleware) commits in the handler transaction together with the intent rows, so after a crash following the commit the redelivered message is skipped as already processed and steps 1 to 3 would never run. A mail relay loop, the console command `app:relay-mail-deliveries` with its `--once` option, created
in T14.2.3 so that S14.2 is testable on its own and run in the compose workers, in the legacy supervisord worker image and in the `mail-relay` container of the `worker-outbox` Deployment that T14.2.3 creates, which the outbox relay of S14.3 shares (T14.3.3; no new Deployment), defined in its own chart file `deploy/chart/templates/worker-outbox.yaml`, therefore polls
`pending` rows that are due (`next_attempt_at <= now()`) and `claimed` rows whose lease has expired and runs steps 1 to 3 for each: claim with a lease, send with the stable `Message-ID`, mark `sent` and set `payload` to NULL, and on a failure release the row back to `pending` with a backoff, or end it `failed` as in step 3, and a takeover of an expired `claimed` row counts as
an attempt (step 1). Each relay pass touches the heartbeat file and refreshes `user_service_worker_heartbeat_age_seconds` (T14.4.10), so the `worker heartbeat stale` alert of T14.15.1 covers `worker-outbox`. The handler's own steps 1 to 3 right after the commit
are only the fast path. The purge
is a cutoff for the rows the relay could not send before the longest token lifetime: it selects `pending`, `claimed` and `skipped` rows with a `token_hash` by the immutable `created_at` (not by `next_attempt_at`, which moves on every release) older than that lifetime, a backstop for the currency check, which already skips an expired token; a row without a token is never
selected. The same purge applies the retention rule: `sent` rows are purged by `sent_at` and `failed` rows with `acknowledged_at` set by `failed_at` once older than a fixed window of 30 days (a configured value
that is never below the 14-day dead-letter retention of US-ADR-19, the longest redrive horizon the bundle defines; the bundle defines no `processed_messages` retention, so none is longer; neither the purge nor the erasure ever deletes an unacknowledged `failed` row) and deletes them, so the table does not grow without bound; each deleted `pending` or `claimed` row (not a
`skipped` one, which is a normal
terminal outcome, and not a `sent` or `failed` one,
which is counted when it ends) increments
`user_service_mail_deliveries_purged_total`, and the mail-delivery alert of T14.15.1 fires on any
increase of that
counter and when `user_service_mail_delivery_oldest_due_age_seconds` (the age of the oldest due `pending` or expired `claimed` row, token-free notices included, defined in T14.4.10) passes a threshold well below the token lifetime; the same alert fires while the durable gauge `user_service_mail_deliveries_failed_unacknowledged{reason}` is above 0 (ticket or page by reason);
`user_service_mail_deliveries_failed_total` is not alerted.

Crash cases: a crash before the handler transaction commits sends nothing and leaves no PostgreSQL token state and no intent (a confirmation token already saved to Valkey stays as an orphan until its TTL, and no mail refers to it), so the retry starts at step 0; a crash after the commit and before or during the send leaves a `pending` row or a `claimed` row whose lease expires,
the redelivery is skipped as already processed, and the mail relay sends the same payload with the same tokens; a crash
after the provider accepts and before the mark is the
accepted residual below. A handler rollback cannot follow a `sent` mark, because steps 1 to 3 run only after the commit.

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

Decision: `MAILER_DSN=smtp://<user>:<pass>@email-smtp.<region>.amazonaws.com:587` supplied by a SealedSecret (sealed with the shared cluster key, one per namespace)
in test and prod, `smtp://mailer:1025` locally; `symfony/amazon-mailer` is removed. The egress policy allows
587 only for pods labelled `vilna.io/egress=external` (FR-29), and the label enables the org egress template class 3: `0.0.0.0/0` minus RFC1918, link-local and the node IPs, on ports 443 and 587, because the k3s NetworkPolicy controller supports only CIDR, selector and port rules, not FQDNs, and the SES addresses are not stable. The label is carried by the web pods (OAuth
providers and R2 avatars) and by the three pods that send mail: `worker-registrations` and `worker-events` (the fast path of US-ADR-9 sends right after the commit) and the outbox relay worker `worker-outbox`. Residual: any labelled pod can reach 587, but only those three mount the SES SMTP SealedSecret (`MAILER_DSN`), so only they can authenticate; the web pods never mount it.
The web pods alone mount the per-namespace R2 S3 API token (a SealedSecret with the access key id and secret) for the avatar store.
An FQDN-capable CNI is a future decision that the org records. T14.13.3 asserts 587 from the two message workers and the relay pod, and the denial of a probe to an RFC1918 address and to a link-local address. All
application mail, token-free notices included, is written as a `mail_deliveries` intent and sent over SMTP by the mail relay or its fast path from the committed intent (US-ADR-9); none of it goes through `send-email` or a Kafka topic, so `user.mail.v1` is not created.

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
two worker Deployments (`worker-registrations`, `worker-events`) each running
`php bin/console messenger:consume <transport> --time-limit=3600 --memory-limit=...` with a liveness
exec command that checks the consumer heartbeat file and not downstream services; the outbox relay as a
third worker (`worker-outbox`, which also runs the mail relay loop; its Deployment and the `mail-relay` container are created in T14.2.3 in the separate file `deploy/chart/templates/worker-outbox.yaml`, because they must exist before the S14.2 gate, and extended by S14.3; T14.8.1 creates `workers.yaml` for `worker-registrations` and `worker-events` only, so neither story waits
for the other's merge); a PreSync Job `migrate` (`php bin/console doctrine:migrations:migrate
--no-interaction --all-or-nothing`); a cleanup CronJob; startup and liveness probe `/healthz`, readiness
`/api/health`; `preStop` sleep and a grace period longer than drain; resources sized from the P2 capacity
data and bounded by the shared cluster (three Cloud VPS 8 nodes of 8 vCPU and 24 GB, shared by every service and by the `-test` namespace, so requests stay small and the namespace quota and the lower test PriorityClass decide), the chart names no storage class and holds no PVC (the platform's volumes use `local-path` on NVMe), web pods are spread over the nodes;
`values.schema.json` makes missing keys fail the render. Worker replicas are fixed (no HPA) because
Kafka partitions bound consumer scaling; the web Rollout uses HPA bounds inside the fixed nodes.

### US-ADR-14 Data move tooling (A1-false)

Decision: the export tool is a Symfony command (`app:export-legacy-store`) that reads a MongoDB-compatible
source through a thin read-only adapter and writes into PostgreSQL through the new ORM mapping, so type
conversion, normalization (`normalized_email`) and constraints are the production ones; the dual-read
verifier (`app:verify-legacy-store`) reads every record from both stores and compares counts, per-record
canonical JSON hashes and a table-level checksum, at millisecond precision for dates. Both cover all 15 collections and apply one eligibility and exclusion policy, implemented once in `LegacyStoreReader` (allow-list LT-1) and called by both commands. A record is excluded when it is (a) a `passkey_challenges` row that is expired or consumed at the snapshot time (rows live for
`PASSKEY_CHALLENGE_TTL_SECONDS`), (b) a `users` row with a plaintext 2FA secret (report-only: it is never imported, because the secret would break US-NFR-6; the runbook runs the encrypt backfill on the old release first, and the cutover gate requires zero such rows or a recorded maintainer decision; before the freeze the runbook, T14.11.1, e-mails each user listed under (b) in
the exclusion report that the account is not carried over and how to register again or contact support), (c) a row that logically depends on an excluded user, or (d) a user-bound
OAuth row of any user, whether or not the user is excluded (reason `ambiguous OAuth identity`). For (c), dependents are found by logical user id, not by foreign key (US-ADR-2 has none between User-context tables), and transitively: `auth_sessions`, `password_reset_tokens`, `pending_two_factor`, `recovery_codes`, `social_identities`, `email_change_requests`,
`passkey_credentials`, `passkey_challenges` (when `user_id` is set) and `social_identity_unlinks` by `user_id`; `auth_refresh_tokens` through `session_id` of an excluded session. For (d), the rule: every `oauth2_access_tokens` and `oauth2_authorization_codes` row with a non-null `user_identifier`, and every `oauth2_refresh_tokens` row (whether its `access_token` is null, points
at an absent token or points at a user-bound one), is excluded and not imported, for every user. Rows with a null `user_identifier` (client-credentials tokens, bound to a client and no user) are not ambiguous and are imported normally, and that grant issues no refresh tokens. The reason: `user_identifier` holds the user's e-mail in this codebase
(`AuthorizationUserDto::getUserIdentifier()` returns the e-mail and `CredentialsRevoker` matches by it), and nothing in the data proves whose address it was when the token was issued: the token has only `expiry` (no issue time), `users` has no address-start timestamp, and `email_change_requests` is deleted when a change is confirmed, so an excluded user's earlier address may
now belong to an eligible user and a token under it would pass for theirs. Refresh tokens are included because `clearExpired` (`AccessTokenManager`, kept by T33.5.3 with the `SET NULL` foreign key) nulls `access_token` on refresh tokens whose access token expired, so live user-bound refresh tokens often have a null `access_token`, and League reads their user (the e-mail) from
the encrypted payload, which is the same ambiguity. Each excluded OAuth row is counted per table in the exclusion report under `ambiguous OAuth identity`; the verifier checks that none is in the target and that the counts equal the report, and does not count them as eligible. Tokens are short-lived, so the cost is that OAuth users sign in once after the switch (accepted;
T14.11.1 announces it in the runbook and the report of T33.12.3 counts the excluded rows by reason). If maintainers find a reliable discriminator later, the one rule in `classify` is the only place to change. The dependent list lives once in
`LegacyStoreReader::classify`, so export and verify cannot differ; the exclusion report names the excluded user as the reason of each dependent.
The export
writes only eligible records and an exclusion report (collection, id, reason, count per reason). The verifier compares counts, per-record hashes and the table checksum over the eligible set (the source filtered by the same policy against the target) and verifies the excluded set separately: the per-reason counts and id lists equal the exclusion report, no excluded id exists in
the target, and the report hash is recorded; a record that is in both sets or in neither fails the run. Isolation from the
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

Drain gate, in this order. (1) The freeze at the gateway route stops new requests, so no new registration and no new event is produced by a new request. (2) The old release's web instances are stopped (scaled to zero) under their graceful shutdown (SIGTERM, which lets every request admitted before the freeze finish; the SIGTERM drain and grace period of US-NFR-3 apply), and the
runbook observes zero running old web instances, because a request admitted before the freeze can still write the user store and can still enqueue a message (a password reset enqueues `send-email`) after the worker would have stopped. A request that outlives the grace period is never treated as done: the runbook aborts the cutover and does not start the dump, and the request
timeout is only an alarm that triggers this abort, never a reason to proceed. On an abort the order is: the shared `messenger-consume` worker is restarted and confirmed to be consuming, the old web instances are restored, both are confirmed healthy, and only then is the freeze lifted, so no traffic is accepted while background processing is down; the old store stays
authoritative. (3) Only after step 2 does the shared worker do the final drain of everything those requests produced. `infrastructure/supervisor/supervisord.conf` runs one `messenger-consume` program (10 processes) that consumes `send-email`, `insert-user-batch` and `domain-events` together, so it may run during step 2 as well; what matters is that its final stop comes after
step 2 and after the final zero reads: `insert-user-batch`, `domain-events` and `send-email` each count zero, and `failed-domain-events` is reviewed and empty. A queue count is visible plus in-flight plus delayed messages: a failed attempt is re-queued with the retry delay of `config/packages/messenger.yaml` (60 s, 120 s and 240 s for `send-email` and `domain-events`), and on
SQS a delayed message is neither visible nor in flight, so the runbook also reads `ApproximateNumberOfMessagesDelayed`; SQS counts are approximate and eventually consistent, so a queue counts as empty only when visible, in-flight and delayed are all zero on two consecutive reads at least 240 s apart (the largest retry delay of the three queues, or the `MESSENGER_RETRY_DELAY_MS`
delay of a failure queue if larger), and that wait counts toward the freeze time. A buffered registration (`UserRegisteredBatchMessageHandler` is a batch handler that acknowledges a job only after `userRepository->save()`, when its batch is flushed) stays in flight until it is saved and acknowledged, so it is saved and acknowledged before the two zero reads can pass, not after
the stop, and the rehearsal checks a batch smaller than the batch size. (4) The worker is then stopped from taking new work and stays stopped until the switch, and the runbook waits until it reports no in-flight job, so every in-flight job has finished or been acknowledged (a job that finishes can enqueue a delayed retry); it then reads visible, in-flight and delayed on the
three queues once more, and if any count is above zero it starts the worker again, returns to step 3 and repeats the two zero reads at least 240 s apart, then stops the worker and rechecks again. (5) The dump starts only when no old web instance is running and this post-stop recheck reads zero for `insert-user-batch`, `domain-events` and `send-email`, so no registration is
half-written when the snapshot is read (the transports are in
`config/packages/messenger.yaml`). The `domain-events` transport holds the same gate, defensively: `EventBusInterface` is aliased to the in-memory bus (`config/services.yaml`), which runs subscribers inside the request, so the transport is normally empty today; but `DomainEventMessageHandler` runs every `app.event_subscriber` subscriber for each envelope on it, and some
subscribers write the user store (`UserConfirmedEventSubscriber` deletes a confirmation token, `EmailChangeRequestedEventSubscriber` replaces the email change request, `UserRegisteredEventSubscriber` saves a confirmation token through `SendConfirmationEmailCommandHandler`), so a message already queued, or one queued after a later switch to the async bus, and handled after the
dump would leave PostgreSQL behind the old store. `send-email` does not write the user store (the mailer handler sends a message), but the shared worker consumes it, so it also reaches 0 before the dump, and a `send-email` backlog that does not clear is covered by the 15-minute freeze alarm and the rollback. `notification-events` does not write the user store either
(`PublishAccountNotificationMessageHandler` publishes to the company bus), so it holds only the switch: the old worker drains it to 0 (its pending and delayed entries), and `failed-send-email` and `failed-notification-events` are reviewed before the switch, or messages left on them would be stranded.

Rollback window: while the freeze is held no live application write reaches PostgreSQL; only the migration
writes (the import and the outbox replay) do, and those are copies of the old store, so a route back to the unchanged old store loses nothing, provided the shared `messenger-consume` worker is restarted and confirmed consuming and the old web instances are scaled back up and healthy before the route goes back or the freeze is lifted. Lifting the freeze, after the post-switch
checks, is the point of no return:
from then on PostgreSQL holds live application writes that the old store lacks, so the runbook (T14.11.3) allows no route back to it and
recovers forward (a fix or a PostgreSQL point-in-time restore from the pgBackRest backups in Cloudflare R2; a CloudNativePG on-demand backup is taken at the freeze and again once the import verify passes, so the restore points are known, and the weekly restore drill on the rehearsal node proves the path). The old store stays snapshotted (US-NFR-12).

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
`event_id`, `event_type`, `trace_id`). The events already carry `ipAddress`, so no request-time code is added. `source_ip` is the client address of the request, read from the `X-Forwarded-For` that the gateway writes: the edge overwrites the client-address header from `CF-Connecting-IP` (Cloudflare Tunnel is the only entry), the gateway trusts it because only the edge can
reach it, strips every client-supplied `X-Forwarded-For` and client-address header and writes `X-Forwarded-For` from the single valid address of the edge-set header (`GATEWAY_CLIENT_ADDRESS_HEADER`, honoured only from a peer inside `GATEWAY_PROXY_TRUSTED_CIDRS`); it falls back to its own peer address only when that header is missing, empty, a list, malformed or from an
untrusted peer, and the rule counts every fallback (rule GW-FR-10 of the
gateway migration plan in `api-gateway-service`, `specs/29-k8s-migration`, and section 3.6 of the platform `migration-strategy.md`; the edge also strips the header when `CF-Connecting-IP` is absent). On the edge path that peer is the edge pod, so every client that hits the fallback shares one address: an accepted residual for the audit `source_ip` and the sign-in limiter,
visible because the case is counted. Symfony `TRUSTED_PROXIES` holds the cluster pod CIDR, because pod IPs are unstable and there is one pod CIDR. The trust comes from the NetworkPolicy that admits ingress to the web pods only from the `api-gateway` namespace, plus the metrics scrape from
`observability` and the service's own verify and smoke Jobs. Accepted residual: those Jobs do reach the auth routes with synthetic accounts, and `TRUSTED_PROXIES` covers the pod CIDR, so such a Job could set `X-Forwarded-For`; they run the service's own code with synthetic accounts in its own namespace and are admitted by the NetworkPolicy, their audit lines carry the id of
the synthetic account, and any `source_ip` they produce is not a real client. Callers outside the namespace other than the gateway stay blocked by the NetworkPolicy. The service never takes the address from an `X-Forwarded-For` that a caller supplies. The user id is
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
window) is accepted. The in-app limiters keep their state in the same store (`cache.app` in `config/packages/rate_limiter.yaml`),
so they restart empty too and are no mitigation; the bound is the edge rate limit of the API gateway, which keeps its own
state, and the fail-closed rule above. The client uses `rediss://`
with an ACL user (S36.42); in prod it uses a Sentinel-aware DSN (a replica plus three Sentinels), so it follows a promotion of the replica, and test uses a single instance with a plain DSN. Today's behaviour is observed first (F20) and the decision is checked against it.

### US-ADR-19 Dead-letter retention and redrive

Decision: every `.dlq` topic is declared with `retention.ms` of at least 1,209,600,000 (14 days); `app:messenger:redrive`
republishes dead-lettered records to the source topic with the original `event_id` and `event_type`, and consumers deduplicate by the pair (an e-mail subscriber then checks each `message_role` row of its pair on its own, and a stranded role row of a redriven record that `processed_messages` skips is sent by the mail relay, not by the redelivery),
so a redriven or snapshot-restored record has one effect. A different, older `EmailChangeRequestedEvent` (a redrive or an `app:replay-outbox` replay) must not replace a newer request: the stale-event rule below. Alerts fire for consumer lag, for any record sitting in a
dead-letter topic and for the outbox backlog age. In prod the platform's Kafka has three KRaft brokers with replication factor 3 and minimum ISR 2 (org decision of 2026-12-12, which settles P-D7 in favour of HA) and test has one broker with replication factor 1 and minimum ISR 1, the topic settings come from values per environment, producers use `acks=all`, and there is no
Kafka backup: disaster recovery is the replication plus the outbox replay;
the outbox is what keeps events during an outage. Published `outbox_messages` rows are kept for `OUTBOX_PUBLISHED_RETENTION_DAYS` (default 14, the recovery window of the 14-day dead-letter retention above) and then purged by the cleanup command `app:cleanup-published-outbox` of the cleanup CronJob, which a partial index on `published_at` serves. The replay command
`app:replay-outbox --from <time> --to <time>` (optionally `--event-type`, `--dry-run`) selects the rows whose `published_at` lies in the window and republishes them with the original `event_id`, `event_type` and key, leaving `published_at` unchanged; consumers deduplicate by `(event_id, event_type)`, so a repeat is safe. An outage older than the retention cannot be replayed
from the outbox (the stated bound of the RPO).

Stale e-mail change events. The order is a per-user counter, not a timestamp, because `occurredOn` has a resolution of one second (`DateTimeInterface::ATOM`). `users.email_change_seq bigint NOT NULL DEFAULT 0` is incremented by `User::requestEmailChange()` for every request and every withdrawal of a pending change. `UpdateUserCommandHandler` re-reads the user row inside the command
transaction with
`UserRepositoryInterface::findForUpdate()` (`SELECT ... FOR UPDATE`; `$command->user` is already loaded) before it applies the update, and the event is recorded in the outbox in that transaction. The cancel path keeps the token consume (`consumeByCancellationToken`, `DELETE ... RETURNING`) in the resolver, before the dispatch; `CancelEmailChangeCommandHandler` then re-reads the user
with `findForUpdate()` and checks first that `users.email` equals the consumed request's `oldEmail` and `users.email_change_seq` equals its `request_seq`, meaning no request, withdrawal or cancel since this one; a row written from an event with a sequence carries `request_seq` of at least 1, because every new store follows a counter bump, so it never reads as 0; a legacy or imported row
(an event without a sequence, in flight at the deploy) has `request_seq` 0 and is accepted only while the counter is 0 and `users.pending_email` equals its `newEmail`, and the equality rejects it after any real request, withdrawal or cancel; otherwise it throws
`EmailChangeSupersededException` (409 Conflict) and changes nothing, with no counter bump and no delete. Only then does `User::cancelEmailChange()` run and increment the counter in the command transaction, which also saves the user; the consume has already deleted the consumed row and, once the guard has passed, the guard rejects any newer sequenced request and any legacy request to a
different address, and the same-address legacy case is the recorded residual (a same-address legacy row can still exist), so the handlers no longer delete by user; the
consumed row is already gone, so a cleanup by its token hash is a no-op and a legacy row stored later is untouched. The transaction and the outbox come with T14.3.3 and the ORM `User` with S33.4,
so the rule takes effect once both have merged; until then events carry 0. Concurrent requests of one user serialise, so the counter is strictly increasing in commit order. `EmailChangeRequestedEvent` carries the value as `sequence` in `toPrimitives()` (a payload without it reads as 0), so it survives the outbox, the topic, a redrive and `app:replay-outbox`.
`EmailChangeRequestedEventSubscriber`, in its writer transaction, takes the exclusive per-user lock `SELECT email, email_change_seq FROM users WHERE id = :id FOR NO KEY UPDATE` first (not `FOR KEY SHARE`, which does not conflict with itself, so two subscribers of one user could interleave). `FOR NO KEY UPDATE` conflicts with itself, so the subscribers of one user serialise, and it still
allows the plain
foreign-key inserts and the `FOR KEY SHARE` reads of the other writers. A redelivery of the same event first finds its own rows and writes nothing: it does not recreate the request, mint a token or send a mail again, and the consumer deduplication on `(event_id, event_type)` also catches it, so a replay of the latest event after confirm and before the user update commits writes nothing.
Otherwise the subscriber skips the event, with no token state, no intent row and no mail, when `users.email` no longer equals the event's `oldEmail`, or when `sequence < users.email_change_seq`; otherwise it replaces the request and stores `request_seq = sequence`. A skip is logged.
The counter is read from the user row, not from the request row, so it still rejects an older event after the request row was consumed. Confirm and cancel delete the request in a transaction of their own that commits before the user update, and a delayed older event that read the old e-mail in that gap finds no request row, but its sequence is below the counter of any newer request, so
it is skipped.
The counter is incremented before an event is published, so it is at least the sequence of every published event, and equals it only while no cancel or withdrawal has happened since the latest request; an event of any older request is always below it. `ConfirmEmailChangeCommandHandler` re-reads the user with `findForUpdate()` in its command transaction and checks first, before the
expiry and duplicate-address branches, that `users.email` equals the consumed request's `oldEmail` and `users.email_change_seq` equals its `request_seq`, meaning no request, withdrawal or cancel since this one; a row written from an event with a sequence carries `request_seq` of at least 1, because every new store follows a counter bump, so it never reads as 0; a legacy or imported row
(an event without a sequence, in flight at the deploy) has `request_seq` 0 and is accepted only while the counter is 0 and `users.pending_email` equals its `newEmail`, and the equality rejects it after any real request, withdrawal or cancel; otherwise it throws
`EmailChangeSupersededException` (409 Conflict) and changes nothing. The expiry and duplicate-address branches, which cancel the pending change, run only after that check, on the locked user, and they do not throw inside the command transaction (a throw would roll the cancellation back after the resolver's consume had committed, leaving a pending address with no request): the handler
cancels, saves and returns a `ConfirmEmailChangeCommandResponse` (`src/User/Application/DTO/`, implementing `CommandResponseInterface`) that the resolver reads from `CommandBusInterface::dispatch()` after the synchronous dispatch and turns into `EmailChangeTokenExpiredException` or `DuplicateEmailException`, so the cancellation commits before the error response and survives it. The
handler always returns `ConfirmEmailChangeCommandResponse` (outcome applied, expired or duplicate address); `ConfirmEmailChangeMutationResolver` narrows it with `CommandResponseTypeGuard::expect()`, as `SignInCommandDispatcher` does, and throws for the two rejection outcomes. The shared `AbstractEmailChangeTokenMutationResolver::__invoke()` ignores the dispatch result today, so the
confirm resolver needs its own override or a hook. Cancel
and confirm: the handlers no longer delete by user; the consumed row is already gone, so a cleanup by its token hash is a no-op and a legacy row stored later is untouched. `completeEmailChange()` does
not bump the counter. A legacy event (0) is processed while the counter is 0, so two legacy events keep today's behaviour (the last
processed wins), and it is skipped once a real request has incremented the counter.
The lock order is consistent: `findForUpdate()` of `UpdateUserCommandHandler` (T14.3.3) and this subscriber take the user row first and the request row they write second. The cancel and confirm paths delete the request row first (the token consume), in a transaction that commits before they lock the user row, so they never hold a request-row lock while waiting for the user row; no cycle
is possible, so there is no deadlock.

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
  S14.7 -> S14.2     the chart parts of T14.2.3 (the worker-outbox Deployment) need the chart; S14.7 is in wave 3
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

- **ID:** R4
  - Risk: ORM behaviour drift in adapters, guards, types, index, expiry
  - Likelihood / impact: M / H
  - Mitigation: pinning tests first; matrix of behaviours; P0 slices
  - Story: S33.1, S21.3
- **ID:** R8
  - Risk: duplicate side effects on redelivery; residual duplicate e-mail after the provider accepts and before the delivery record is marked (accepted)
  - Likelihood / impact: M / M
  - Mitigation: idempotency per handler and subscriber; static check
  - Story: S14.2
- **ID:** R36
  - Risk: export loses or alters records
  - Likelihood / impact: M / H
  - Mitigation: export through the mapping, dual-read, checksums, rehearsal, old store kept
  - Story: S33.11, S33.12
- **ID:** R39
  - Risk: schedule
  - Likelihood / impact: M / M
  - Mitigation: S21.6 reconciliation; compose-only tasks first
  - Story: all
- **ID:** US-R1
  - Risk: closed `EntityManager` after a failed flush in a worker
  - Likelihood / impact: M / H
  - Mitigation: reset policy and test
  - Story: S33.4
- **ID:** US-R2
  - Risk: 100 percent coverage and MSI make the rewrite of 102 test files the main cost
  - Likelihood / impact: H / M
  - Mitigation: estimate reconciliation; keep unit tests thin, put SQL proof in integration tests
  - Story: S33.4, S33.5
- **ID:** US-R3
  - Risk: PgBouncer transaction mode breaks prepared statements or migrator locks
  - Likelihood / impact: M / M
  - Mitigation: S21.5; `-rw` service for the migration Job (org C4)
  - Story: S21.5, S33.9
- **ID:** US-R4
  - Risk: outbox plus idempotency add latency and a new failure mode to registration
  - Likelihood / impact: M / M
  - Mitigation: load test registration; relay lag alert; rollback by flag
  - Story: S14.3, S14.13
- **ID:** US-R5
  - Risk: key regeneration under A1-false invalidates tokens and 2FA
  - Likelihood / impact: L / H
  - Mitigation: fingerprint check; human-only sealing
  - Story: S14.10
- **ID:** US-R6
  - Risk: `make deptrac --fail-on-uncovered` needs new vendor layers (`Prometheus`, `OpenFeature`, the shared Kafka package) and the `Aws` layer becomes empty (and an `AsyncAws` layer narrowed to the avatar-store paths is added, since the plan uses `async-aws/s3` while OQ-8 stays open pending org confirmation); `deptrac.yaml` is protected
  - Likelihood / impact: M / L
  - Mitigation: one maintainer-labelled PR step, batched; stale `phpinsights.php` exempt entries are harmless and left alone
  - Story: S14.4, S14.5, S14.6
- **ID:** US-R7
  - Risk: `user.events.v1` leaks PII
  - Likelihood / impact: M / H
  - Mitigation: field allow-list schema test, OQ-1
  - Story: S14.3
- **ID:** US-R8
  - Risk: the deployed smoke is read as a replacement for a legacy lane
  - Likelihood / impact: M / H
  - Mitigation: test-gate map, `check-gate-lanes`, full Behat on every pull request and on the merged SHA (`US-ADR-16`)
  - Story: S14.14, S14.9
- **ID:** US-R9
  - Risk: the deployed smoke leaves accounts in TEST or runs write calls in prod
  - Likelihood / impact: M / M
  - Mitigation: synthetic accounts, cleanup that fails the Job, read-only prod suite enforced by the template
  - Story: S14.14
- **ID:** US-R10
  - Risk: audit lines keep a source address for 400 days (personal data)
  - Likelihood / impact: M / M
  - Mitigation: allow-listed fields, no e-mail, locked archive, OQ-11 privacy review
  - Story: S14.18
- **ID:** US-R11
  - Risk: the prod reviewer gate slows an incident fix or is bypassed
  - Likelihood / impact: L / M
  - Mitigation: expedited path keeps the reviewer and is logged; OQ-10
  - Story: S14.7
- **ID:** US-R12
  - Risk: loss of the whole EU site is a restore onto the rehearsal node with a measured RTO, where the legacy AWS stack used two zones
  - Likelihood / impact: L / H
  - Mitigation: accepted by the owner (P-D7); measured RTO and RPO signed before any step above 5 percent
  - Story: S14.13, S14.12

## 7. Quality attribute view

Availability: canary with verify Jobs in TEST and an analysis step in prod, PDB, 2 replicas, expand-only migrations; three nodes of one provider region with a rehearsal node in a second region, so the loss of the EU site is a restore onto the rehearsal node (P-D7, settled in favour of HA by the org decision) with measured RTO and RPO. Consistency: single database transaction for
aggregate plus outbox; guards atomic. Security: unchanged hashing and encryption, keys from Secrets, no AWS
credentials (the SES SMTP credentials are a SealedSecret), hardened pods. Performance: p95 budgets after P2; PgBouncer pooling; worker mode retained.
Observability: metrics, JSON logs, trace id, a Perses dashboard, alert rules with runbook links, Slack and issue routing, authentication audit lines in a 400-day archive. Maintainability: Deptrac layers intact, no new class-type
directories without maintainer approval (`code-organization`). Portability: SMTP, Kafka, PostgreSQL,
Valkey, no cloud SDK.

## 8. Skills that govern the later implementation (repo rules)

`database-migrations` and `query-performance-analysis` need updating for PostgreSQL (the former still says
MySQL); `cache-management` is unaffected; `observability-instrumentation` is rewritten for Prometheus;
`structurizr-architecture-sync` (`workspace.dsl` has `sqs`, `ses`, `database` components) is run in S14.5
and S33.10; `load-testing` runs in S14.13 and S14.14 (the deployed k6 smoke); `documentation-sync` runs at the end of every story. Editing
`.claude/**` is a maintainer action and is not part of this planning PR.
