# Research: user-service Kubernetes migration (E14) and Doctrine ODM to ORM move (E33)

Bundle: `specs/573-k8s-migration-e14-e33/` · Epic issues: VilnaCRM-Org/user-service#573 (E14) and
VilnaCRM-Org/user-service#572 (E33) · Date: 2026-12-06 · Inventory baseline: 7b81574 (main merged) · Mode: planning only, no production code.

Org source of truth (approved 2026-12-06): `specs/issue-307-k8s-native-platform/migration-strategy.md`,
`prd.md`, `architecture.md` and `epics.md` in VilnaCRM-Org/bootstrap-infrastructure#311. This file
inventories what user-service really contains today, so that every repo task in `epics.md` is
grounded in code. File paths are relative to the repository root.

## 1. Scope of this repository's part of the migration

| Org epic                                     | Org stories owned here                   | Org stories with a user-service slice |
| -------------------------------------------- | ---------------------------------------- | ------------------------------------- |
| E14 Run user-service on Kubernetes (#573)    | S14.1 to S14.13                          | none                                  |
| E33 Doctrine ODM to ORM on PostgreSQL (#572) | S33.1 to S33.12                          | none                                  |
| E21 P0 spike: Doctrine ORM on PostgreSQL     | none (owner is bootstrap-infrastructure) | S21.1, S21.2, S21.3, S21.5            |
| E28 P0 spike: GO Feature Flag                | none (owner is bootstrap-infrastructure) | S28.2                                 |

Total: 13 + 12 + 4 + 1 = 30 stories. Org planned effort: 39 + 43 + 11 + 2 = 95 engineer-days.

## 2. Current runtime and tooling

| Area                                      | Today                                                                                                                                                                                                                                                                                                                                                                                                                                            | Evidence                                                                                        |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
| Language and framework                    | PHP 8.4, Symfony 7.4 components (some `8.1.*` pins), API Platform 4.1, FrankenPHP 1.4 worker mode                                                                                                                                                                                                                                                                                                                                                | `composer.json`, `Dockerfile`                                                                   |
| Persistence                               | MongoDB 8 through Doctrine ODM 2.10 (`doctrine/mongodb-odm`, `-bundle`, `api-platform/doctrine-odm`, `ext-mongodb` 2.4.1, `mongodb/mongodb`). `doctrine/orm ^3.3` and `doctrine/dbal 4.4` are already installed, but there is no `doctrine/doctrine-bundle`, no migrations bundle and no `pdo_pgsql`                                                                                                                                             | `composer.json`, `composer.lock`, `Dockerfile`                                                  |
| API Platform persistence                  | `api_platform.doctrine: false`. The only collection provider is `UserCollectionProvider` (own record, `ArrayPaginator`). No Doctrine filters or Doctrine paginator are used                                                                                                                                                                                                                                                                      | `config/packages/api_platform.yaml`, `src/User/Application/Provider/UserCollectionProvider.php` |
| Messaging                                 | Symfony Messenger with 7 transports (section 5): 3 on AWS SQS (`symfony/amazon-sqs-messenger`: `send-email`, `insert-user-batch`, `domain-events`), their 2 failure transports (`failed-send-email`, `failed-domain-events`), and the pair `notification-events` and `failed-notification-events` on a Redis DSN that relays account notifications to the company Kafka topic `notifications` through `ext-rdkafka` (already in `composer.json`) | `config/packages/messenger.yaml`, `.env`                                                        |
| Cache, lockout, OAuth state, rate limiter | One Redis (`redis:8.0.0-alpine` in compose): `cache.app`, `cache.user`, `RedisAccountLockoutProvider`, `RedisOAuthStateRepository`, `RedisTokenRepository`, Symfony rate limiter. Maps to the standalone Valkey with no code change (strategy 5.4 step 3)                                                                                                                                                                                        | `config/packages/cache.yaml`, `config/services.yaml`                                            |
| Object storage                            | Avatars (profile photos) are re-encoded and stored by `S3AvatarStorage` through `Aws\S3\S3Client` (`S3ClientFactory`, `AVATAR_S3_*`; empty endpoint means AWS, a URL means an S3-compatible store); `aws/aws-sdk-php` is therefore still needed after SQS and SES are gone (finding F15)                                                                                                                                                         | `src/User/Infrastructure/Adapter/S3AvatarStorage.php`, `.env`                                   |
| Metrics                                   | AWS EMF over logs: 58 files under `*Observability*` (emitter, payload factory, validators, collections, value objects)                                                                                                                                                                                                                                                                                                                           | `src/Shared/**/Observability/**`                                                                |
| Mail                                      | `symfony/mailer` with `MAILER_DSN`. Dev is MailCatcher SMTP. `symfony/amazon-mailer` is installed and `docs/advanced-configuration.md` recommends `ses+api://default?region=eu-central-1` with an ECS task role                                                                                                                                                                                                                                  | `config/packages/mailer.yaml`, `docs/advanced-configuration.md`                                 |
| Image                                     | One Dockerfile with stages `frankenphp_base`, `frankenphp_dev`, `frankenphp_prod`, `app_workers`. Runs as root, installs git, composer and build tools in the runtime base, bakes `.env` and `composer dump-env prod` output, `HEALTHCHECK` curls the Caddy admin endpoint `localhost:2019/metrics`                                                                                                                                              | `Dockerfile`, `.dockerignore`                                                                   |
| Workers                                   | `app_workers` runs supervisord with `messenger:consume send-email insert-user-batch domain-events --time-limit=3600` (10 processes) and, as a second program because the Redis transport connects when the receiver is built, `messenger:consume notification-events --time-limit=3600` (10 processes); privileged in compose                                                                                                                    | `infrastructure/supervisor/supervisord.conf`, `worker-healthcheck`                              |
| CI                                        | 25 workflow files. AWS appears only in `publish-poc-images.yml` (OIDC to ECR in `eu-central-1`, CODEOWNERS-protected) plus `scripts/poc_image_publisher.py`, `scripts/poc_release_manifest.py`, `.github/deploy.md`, `docs/poc-image-publishing.md`, `make test-poc-publisher`                                                                                                                                                                   | `.github/workflows/`, `.github/CODEOWNERS`                                                      |
| Quality gates                             | PHPUnit unit suite with a 100 percent line-coverage gate (773 unit test files), 57 integration test files, 36 Behat feature files, Infection `--min-msi=100 --min-covered-msi=100`, PHPInsights 100/94/100/100, Deptrac 0 (`--fail-on-uncovered`), Psalm level 8, Schemathesis, Spectral, openapi-diff, K6 load tests, memory-leak tests                                                                                                         | `Makefile`, `.claude/php-sdlc.yml`, `.github/required-pr-checks.txt`                            |
| Protected files                           | `phpinsights.php`, `phpinsights-tests.php`, `psalm.xml`, `deptrac.yaml`, `infection.json5`, `phpmd-strict.xml`, `phpmd.tests.xml`, `.php-cs-fixer.dist.php` (locked by `scripts/validate-configuration.sh`); `.github/CODEOWNERS`, `publish-poc-images.yml`, `scripts/poc_image_publisher.py` (CODEOWNERS)                                                                                                                                       | `scripts/validate-configuration.sh`, `.github/CODEOWNERS`                                       |

## 3. ODM inventory (the E33 surface)

Mappings are XML under `config/doctrine/`, registered in `config/packages/doctrine_mongodb.yaml` (three
mapping roots, database name `user_service`, five custom types). Domain classes carry no annotations.

### 3.1 Documents (15 collections) and one mapped superclass

| #   | Class                                                                                 | Collection                   | Id                                  | Indexes (as mapped today)                                                                                      | Mapping file                                                      |
| --- | ------------------------------------------------------------------------------------- | ---------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| 1   | `App\User\Domain\Entity\User` (new fields `hasPassword`, `pendingEmail`, `avatarKey`) | `users`                      | `domain_uuid`, client assigned      | unique partial `normalizedEmail`; `email`; (`initials`, `id`); (`confirmed`, `id`)                             | `config/doctrine/User/User.mongodb.xml`                           |
| 2   | `App\User\Domain\Entity\AuthSession`                                                  | `auth_sessions`              | string, client assigned             | (`userId`, `revokedAt`); `expiresAt`; `revokedAt`                                                              | `.../AuthSession.mongodb.xml`                                     |
| 3   | `App\User\Domain\Entity\AuthRefreshToken`                                             | `auth_refresh_tokens`        | string                              | unique `tokenHash`; (`sessionId`, `revokedAt`); `expiresAt`                                                    | `.../AuthRefreshToken.mongodb.xml`                                |
| 4   | `App\User\Domain\Entity\PasswordResetToken`                                           | `password_reset_tokens`      | `tokenValue` (SHA-256 of the token) | `userID`; `expiresAt`; `createdAt`; (`userID`, `isUsed`, `expiresAt`)                                          | `.../PasswordResetToken.mongodb.xml`                              |
| 5   | `App\User\Domain\Entity\PendingTwoFactor`                                             | `pending_two_factor`         | string                              | `userId`; `expiresAt` with `expireAfterSeconds=0` (a TTL index; the second is on `passkey_challenges`, row 12) | `.../PendingTwoFactor.mongodb.xml`                                |
| 6   | `App\User\Domain\Entity\RecoveryCode`                                                 | `recovery_codes`             | string                              | (`userId`, `usedAt`); `usedAt`                                                                                 | `.../RecoveryCode.mongodb.xml`                                    |
| 7   | `App\OAuth\Domain\Entity\SocialIdentity`                                              | `social_identities`          | string                              | unique (`provider`, `provider_id`); unique (`user_id`, `provider`); `user_id`                                  | `config/doctrine/OAuth/Domain/SocialIdentity.mongodb.xml`         |
| 8   | `League\...\Model\Client`                                                             | `oauth2_clients`             | `identifier` (from superclass)      | `active`                                                                                                       | `config/doctrine/OAuth/League/Client.mongodb.xml`                 |
| 9   | `League\...\Model\AccessToken`                                                        | `oauth2_access_tokens`       | `identifier`                        | `expiry`; `userIdentifier`; `client` (reference by id)                                                         | `.../AccessToken.mongodb.xml`                                     |
| 10  | `League\...\Model\AuthorizationCode`                                                  | `oauth2_authorization_codes` | `identifier`                        | `expiry`; `userIdentifier`; `client`                                                                           | `.../AuthorizationCode.mongodb.xml`                               |
| 11  | `League\...\Model\RefreshToken`                                                       | `oauth2_refresh_tokens`      | `identifier`                        | `expiry`; `accessToken` (nullable reference by id)                                                             | `.../RefreshToken.mongodb.xml`                                    |
| 12  | `App\User\Domain\Entity\EmailChangeRequest` (new)                                     | `email_change_requests`      | `confirmationTokenHash` (SHA-256)   | unique `cancellationTokenHash`; unique `userID` (one pending request per user); `expiresAt` (plain, not TTL)   | `.../EmailChangeRequest.mongodb.xml`                              |
| 13  | `App\User\Domain\Entity\PasskeyChallenge` (new)                                       | `passkey_challenges`         | string, client assigned             | (`purpose`, `user_id`); `expires_at` with `expireAfterSeconds=0` (TTL)                                         | `.../PasskeyChallenge.mongodb.xml`                                |
| 14  | `App\User\Domain\Entity\PasskeyCredential` (new)                                      | `passkey_credentials`        | string, client assigned             | unique `credential_id`; `user_id`                                                                              | `.../PasskeyCredential.mongodb.xml`                               |
| 15  | `App\OAuth\Domain\Entity\UnlinkedSocialIdentity` (new)                                | `social_identity_unlinks`    | string, client assigned             | unique (`user_id`, `provider`, `provider_id`)                                                                  | `config/doctrine/OAuth/Domain/UnlinkedSocialIdentity.mongodb.xml` |
| S   | `League\...\Model\AbstractClient` (mapped superclass)                                 | none                         | `identifier`                        | none                                                                                                           | `.../AbstractClient.mongodb.xml`                                  |

The org plan counts 11 collections and 1 superclass; at `7b81574` the tree has 15 collections and 1 superclass (16 mapping files, `find config/doctrine -name '*.xml' | wc -l`), the four new ones being rows 12 to 15. The `User` document gained three nullable fields: `hasPassword` (null reads as true), `pendingEmail` and `avatarKey` (the avatar URL is transient and derived on load by `AvatarUrlHydrationListener`). The four League models are vendor classes
(`league/oauth2-server-bundle` v1.1.1) that the repository maps itself because persistence is `custom`.

### 3.2 Five custom types

| Type name             | Class                                                       | PHP side                             | Stored as       | Note                                                    |
| --------------------- | ----------------------------------------------------------- | ------------------------------------ | --------------- | ------------------------------------------------------- |
| `domain_uuid`         | `src/Shared/Infrastructure/DoctrineType/DomainUuidType.php` | `App\Shared\Domain\ValueObject\Uuid` | string          | rejects an invalid UUID with `InvalidArgumentException` |
| `oauth2_scope`        | `src/OAuth/Infrastructure/DoctrineType/OAuth2ScopeType.php` | `list<Scope>`                        | list of strings |                                                         |
| `oauth2_grant`        | `.../OAuth2GrantType.php`                                   | `list<Grant>`                        | list of strings |                                                         |
| `oauth2_redirect_uri` | `.../OAuth2RedirectUriType.php`                             | `list<RedirectUri>`                  | list of strings |                                                         |
| `oauth_provider`      | `.../OAuthProviderType.php`                                 | `OAuthProvider`                      | string          |                                                         |

All five extend the ODM `Type` and carry `closureToMongo()` and `closureToPHP()` code strings
(`@infection-ignore-all`). Each gets a new DBAL twin class (`*DbalType`, SQL declaration, jsonb for lists) registered under the same type name in `doctrine.yaml`; the ODM classes stay in `doctrine_mongodb.yaml` until S33.10 deletes them.
Seven unit test files cover the OAuth types, two cover `DomainUuidType`. `phpinsights.php` lists the
four files as exempt paths (protected config).

### 3.3 Eleven document repositories

| Repository                                      | Interface                                   | Special operations (ODM specific)                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `MongoDBUserRepository`                         | `UserRepositoryInterface`                   | duplicate key code 11000 plus message sniffing for `normalizedEmail`; `findByEmails`, `findByEmailCaseInsensitive` with a legacy `$expr/$toLower/$trim` branch; batch persist with `clear()`; `deleteAll()`                                                                                                                           |
| `MongoDBAuthSessionRepository`                  | `AuthSessionRepositoryInterface`            | `revokeOtherActiveByUserId` (`updateMany`, returns modified count, clears the identity map)                                                                                                                                                                                                                                           |
| `MongoDBAuthRefreshTokenRepository`             | `AuthRefreshTokenRepositoryInterface`       | `revokeBySessionId` (`updateMany`); `supersedeActiveBySessionId` (new, `updateMany` that marks every unrotated, unrevoked token of the session except one as rotated with grace used, then `clear`); `markAsRotatedIfActive` and `markGraceUsedIfEligible` (guarded `updateOne`)                                                      |
| `MongoDBPasswordResetTokenRepository`           | `PasswordResetTokenRepositoryInterface`     | `findByToken` hashes with SHA-256; `deleteAll`; `saveBatch`                                                                                                                                                                                                                                                                           |
| `MongoDBPendingTwoFactorRepository`             | `PendingTwoFactorRepositoryInterface`       | `consumeIfActive` (guarded remove, single use)                                                                                                                                                                                                                                                                                        |
| `MongoDBRecoveryCodeRepository`                 | `RecoveryCodeRepositoryInterface`           | `markAsUsedIfUnused` (guarded `updateOne`); `countUnusedByUserId`; `deleteByUserId`                                                                                                                                                                                                                                                   |
| `MongoDBSocialIdentityRepository`               | `SocialIdentityRepositoryInterface`         | lookup by (provider, providerId) and (userId, provider); `findByUserId` oldest first; `delete`; `removeAndRecordUnlink` and `saveAndForgetUnlink` write the identity and the unlink record in one flush; duplicate-key code 11000 mapped to `ProviderAlreadyLinkedException` or `ProviderAccountAlreadyLinkedException` by index name |
| `MongoDBUnlinkedSocialIdentityRepository` (new) | `UnlinkedSocialIdentityRepositoryInterface` | `save` keeps the first tombstone (a duplicate-key failure on the tombstone index is swallowed and the object detached); `findByUserAndProviderAccount`; `delete`                                                                                                                                                                      |
| `MongoDBEmailChangeRequestRepository` (new)     | `EmailChangeRequestRepositoryInterface`     | `consumeByConfirmationToken` and `consumeByCancellationToken` are `findAndRemove` by the SHA-256 of the plain token (atomic, one winner); `findByUserId` newest first; `deleteByUserId`; expiry is checked by the caller (`isExpired`)                                                                                                |
| `MongoDBPasskeyChallengeRepository` (new)       | `PasskeyChallengeRepositoryInterface`       | `claimActive` and `claimActiveForUser` (guarded `updateOne`: id, purpose, `expiresAt > now`, `consumedAt` null, optional user id; then `clear(PasskeyChallenge)` and reload); `delete`                                                                                                                                                |
| `MongoDBPasskeyCredentialRepository` (new)      | `PasskeyCredentialRepositoryInterface`      | `recordUsage` (guarded `updateOne` on the expected `credentialRecord`, then `detach`); `findByCredentialId`, `existsByCredentialId` (count), `findByUserId` (no sort), `deleteByUserId` (then `clear(PasskeyCredential)`)                                                                                                             |

Supporting classes that stay or change with them: `MongoDBWriteResultCounter` (ODM write-result
adapter, to be deleted), `CachedUserRepository` and `UserRepositoryDecorator` (Valkey cache decorator;
`UserRepositoryDecorator` is unchanged, but `CachedUserRepository` is not ODM-free: it injects the
`DocumentManager` and uses `contains`, `find` and `getUnitOfWork()->getOriginalDocumentData()` to reattach
cached users and to tag the previous e-mail, and `find` accepts and ignores an ODM `_lockVersion`; it is
ported in S33.4, finding F17),
`LoadTestUsersFileRepository`, `RedisTokenRepository` and `RedisOAuthStateRepository` (not ODM).

### 3.4 Five League OAuth persistence adapters

`config/packages/league_oauth2_server.yaml` sets `persistence.custom` to five classes in
`src/OAuth/Infrastructure/Adapter/`: `ClientManager`, `AccessTokenManager` (honours
`OAUTH_PERSIST_ACCESS_TOKEN`), `RefreshTokenManager`, `AuthorizationCodeManager`, `CredentialsRevoker`.
They use `DocumentManager` and the ODM query builder (`updateMany`, `remove`, `field()->in()`,
`->all()`, `->references()`). Notable behaviours to pin:

- `AccessTokenManager::clearExpired` unlinks refresh tokens (`accessToken` set to null) before removing
  expired access tokens.
- `AuthorizationCodeManager::save` calls `refresh()` after `flush()`.
- `ClientManager::save` dispatches `PreSaveClientEvent` first; `list()` filters with `$all` on `grants`,
  `redirectUris` and `scopes`.
- `CredentialsRevoker` revokes by user identifier (string) and by client, including the refresh tokens
  reached through the access tokens.
- `ClientManager::remove` does not cascade: tokens of a removed client are orphaned (no referential
  integrity in the ODM mapping).

### 3.5 Compare-and-swap operations (what the org text calls the version CAS)

No document in this repository has a version field or an ODM `@Version`. The atomic operations are
guarded single-document writes whose boolean result is the **modified** (or deleted) count reported by
`MongoDBWriteResultCounter` (`getModifiedCount()` / `getDeletedCount()`); because every guard flips a
value (null to a date, false to true), modified and matched counts coincide for them:

| Operation                                                                       | Guard predicate                                                                                                                                                         | Used by                                       |
| ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------- |
| `markAsRotatedIfActive(tokenHash, rotatedAt)`                                   | `tokenHash = ? AND rotatedAt IS NULL AND revokedAt IS NULL AND expiresAt > rotatedAt` then set `rotatedAt`                                                              | `RefreshTokenCommandHandler` line 197         |
| `markGraceUsedIfEligible(tokenHash, windowStart, now)`                          | `tokenHash = ? AND rotatedAt >= windowStart AND graceUsed = false AND revokedAt IS NULL AND expiresAt > now` then set `graceUsed`                                       | `RefreshTokenCommandHandler` line 260         |
| `markAsUsedIfUnused(id, usedAt)`                                                | `id = ? AND usedAt IS NULL` then set `usedAt`                                                                                                                           | recovery code redemption                      |
| `consumeIfActive(id, now)`                                                      | delete where `id = ? AND expiresAt >= now`; true when a row was deleted                                                                                                 | pending 2FA completion                        |
| `revokeBySessionId`, `revokeOtherActiveByUserId`                                | bulk update where `revokedAt IS NULL`                                                                                                                                   | sign-out flows                                |
| `supersedeActiveBySessionId(sessionId, exceptTokenId, at)`                      | bulk update where `sessionId = ? AND rotatedAt IS NULL AND revokedAt IS NULL AND id <> ?`, set `rotatedAt` and `graceUsed = true`; clears the class when rows changed   | refresh-token rotation                        |
| `claimActive(id, purpose, now)`, `claimActiveForUser(id, purpose, userId, now)` | `id = ? AND purpose = ? AND expiresAt > now AND consumedAt IS NULL [AND userId = ?]` then set `consumedAt`; the claimed row is reloaded after `clear(PasskeyChallenge)` | passkey registration and sign-in ceremonies   |
| `recordUsage(credential, expectedCredentialRecord)`                             | `id = ? AND credentialRecord = expected` then set `credentialRecord` and `lastUsedAt`; the credential is detached; true when a row changed                              | passkey assertion (replay and counter update) |
| `consumeByConfirmationToken`, `consumeByCancellationToken`                      | `findAndRemove` where the token hash column equals `sha256(plain)`; returns the removed row, so exactly one caller gets it                                              | e-mail change confirm and cancel              |

Identity-map handling after these writes differs per operation and is part of the pinned behaviour
(appendix A, B24 and B25 of `epics.md`): the bulk writes `revokeBySessionId`, `revokeOtherActiveByUserId`,
`supersedeActiveBySessionId` and the `RecoveryCode` `deleteByUserId` call `DocumentManager::clear(<Class>)` when rows changed; the `PasskeyCredential` `deleteByUserId` calls it unconditionally; the `EmailChangeRequest` `deleteByUserId` never clears; `markAsUsedIfUnused`
does not clear but loads the managed `RecoveryCode` and calls `markAsUsed()` on it
(`syncManagedRecoveryCodeUsage`); `markAsRotatedIfActive`, `markGraceUsedIfEligible` and `consumeIfActive`
neither clear nor sync, so an already-managed instance stays stale in the same unit of work.

Consequence for E33: the story text "`UPDATE ... WHERE version = ?`" is satisfied by
`UPDATE ... WHERE <guard predicate>` with "zero affected rows means the guard failed". Adding a version
column is not required by any current behaviour (decision `US-ADR-3`).

### 3.6 Mongo-only behaviour with no relational twin

- Partial unique index on `normalizedEmail`: filter is `exists AND > ''` (non-empty). It is **not** a
  soft-delete filter; `User` has no soft-delete or `deletedAt` field (grep over `src/` and `config/`).
- TTL indexes (`expireAfterSeconds=0`) on `pending_two_factor.expiresAt` and on
  `passkey_challenges.expires_at`. Correctness does not depend on either TTL because `consumeIfActive`
  re-checks `expiresAt >= now` and `claimActive` re-checks `expiresAt > now`; the TTLs only remove dead
  rows. `email_change_requests.expiresAt` has a plain index and no TTL, so expired requests are never
  removed today (the caller checks `isExpired`; the same holds on PostgreSQL unless a cleanup is added).
- Error-message sniffing for unique indexes: `MongoDBUnlinkedSocialIdentityRepository` looks for the index
  name `user_id_1_provider_1_provider_id_1` in the message, and `MongoDBSocialIdentityRepository` for
  `provider_1_provider_id_1` and `user_id_1_provider_1` after code 11000; both become constraint-name
  mapping.
- Mongo-bound tools: `app:backfill-user-normalized-emails` (three classes), `app:backfill-social-accounts-has-password`
  and `app:encrypt-plaintext-two-factor-secrets` (raw collection access, 5 classes with their commands), and
  `app:passkey:assert-production-readiness`, which lists the collection indexes of the passkey documents
  and is run by a make target with a `mongosh` user creation (`Makefile` lines 50 and 485 to 489).
- `AvatarUrlHydrationListener` is an ODM `postLoad` listener (`LifecycleEventArgs::getDocument()`);
  `CachedUserRepository` reads the unit of work (see 3.3).
- Legacy record handling: `MongoDBUserRepository::findLegacyByNormalizedEmails` uses
  `$expr/$toLower/$trim` for rows without `normalizedEmail`, and
  `src/User/Infrastructure/Command/BackfillUserNormalizedEmails*.php` (Mongo `bulkWrite`) repairs them.
- `ServiceDocumentRepository`, `DocumentManager::clear(Class)`, `detach`, `refresh`, `createQueryBuilder`
  are used across 36 source files (list in section 6).

## 4. Health, probes and keys

| Topic            | Today                                                                                                                                                                                                                  | Gap against org S14.1                                                                                          |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| Readiness        | `GET /api/health` (`HealthCheckController`, 204) dispatches `HealthCheckEvent` to `DBCheckSubscriber` (Mongo `ping`), `CacheCheckSubscriber`, `BrokerCheckSubscriber` (`SqsClient::getQueueUrl('health-check-queue')`) | broker check must become a Kafka metadata check; DB check must become a PG `SELECT 1`                          |
| Liveness         | `/healthz` is allow-listed in `config/packages/security.yaml` and `PublicAccessResolver` but **no controller or route serves it**                                                                                      | story S14.1 must add the route                                                                                 |
| Container health | `HEALTHCHECK curl localhost:2019/metrics` (Caddy admin) and supervisord process check for workers                                                                                                                      | replaced by Kubernetes probes; the process-count check moves to a worker liveness command                      |
| JWT keys         | `composer post-install-cmd` and `docker-entrypoint.sh` run `lexik:jwt:generate-keypair --skip-if-exists`; Dockerfile chmods `config/jwt/*.pem`                                                                         | keys must come from a mounted Secret, never be generated in the pod (#532, FR-73)                              |
| Other secrets    | `.env` is committed with `APP_SECRET=2e22...`, empty `OAUTH_ENCRYPTION_KEY` and `TWO_FACTOR_ENCRYPTION_KEY`; `.env` and `composer dump-env prod` are baked into the image                                              | no baked `.env` (S14.1 AC); fail readiness when a required key is missing                                      |
| Timeouts         | OAuth provider HTTP timeouts exist (`OAUTH_PROVIDER_HTTP_*`); Redis, DB, SMTP and Kafka timeouts are defaults                                                                                                          | #533 inventory in S14.1                                                                                        |
| CORS             | `nelmio_cors` regex origin from `CORS_ALLOW_ORIGIN` (default `(?!)`); `FRONTEND_BASE_URL` empty in `.env`; `X-Request-Id` and `X-Correlation-Id` allowed as an interim measure until gateway cut-over                  | chart value `frontendBaseUrl` feeds both (S14.7)                                                               |
| Rate limiting    | in-app Symfony limiter (`ApiRateLimitListener`, state in `cache.app`)                                                                                                                                                  | stays as is; moving limits to the gateway is a separate, product-owner-directed track and is out of scope here |

## 5. Messaging inventory (S14.2 to S14.5)

| Transport (Messenger)                                                                                               | DSN env                                           | Routed message                                                   | Consumer                                                                                                                                                                                                                                                                                         | Notes                                                                                                                                                                                                                                                        |
| ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `send-email` (retry 3, delay 60 s, failure transport `failed-send-email`)                                           | `SEND_EMAIL_TRANSPORT_DSN`                        | `Symfony\Component\Mailer\Messenger\SendEmailMessage`            | Symfony mailer handler                                                                                                                                                                                                                                                                           | a redelivery sends the mail twice                                                                                                                                                                                                                            |
| `failed-send-email`                                                                                                 | `FAILED_EMAIL_TRANSPORT_DSN`                      | none (failure transport, `InfiniteRetryStrategy`)                | not consumed automatically                                                                                                                                                                                                                                                                       |                                                                                                                                                                                                                                                              |
| `insert-user-batch`                                                                                                 | `INSERT_USER_BATCH_TRANSPORT_DSN`                 | `App\User\Application\Message\UserRegisteredMessage`             | `UserRegisteredBatchMessageHandler` (`BatchHandlerInterface`) saves the user, publishes `UserRegisteredEvent`                                                                                                                                                                                    | redelivery hits the unique email index and `DuplicateEmailException`                                                                                                                                                                                         |
| `domain-events` (retry 3, failure `failed-domain-events`)                                                           | `DOMAIN_EVENTS_TRANSPORT_DSN`                     | `DomainEventEnvelope`                                            | `DomainEventMessageHandler` runs every matching `DomainEventSubscriberInterface`; a failing subscriber is logged, a metric is emitted and the message is acknowledged                                                                                                                            | every subscriber under `src/User/Application/EventSubscriber`, `src/User/Infrastructure/EventSubscriber` and `src/OAuth/Infrastructure/EventSubscriber` that handles the event class; redelivery repeats side effects (e-mails, cache invalidation, metrics) |
| `notification-events` (retry 8, delay 1 s, multiplier 4, max 5 min, failure transport `failed-notification-events`) | `NOTIFICATION_EVENTS_TRANSPORT_DSN` (a Redis DSN) | `App\User\Application\Message\PublishAccountNotificationMessage` | `PublishAccountNotificationMessageHandler` writes the `BusEnvelope` (key = user id) to the Kafka topic `notifications` through `RdKafkaBusEnvelopePublisher` (idempotent producer, all in-sync replicas, 64 KiB record limit, UUID v5 envelope ids); kill switch `ACCOUNT_NOTIFICATIONS_ENABLED` | the Redis queue only decouples the request from the broker; no consumer outside user-service reads it                                                                                                                                                        |
| `failed-notification-events`                                                                                        | `FAILED_NOTIFICATION_EVENTS_TRANSPORT_DSN`        | none (failure transport, manual redrive)                         | not consumed automatically                                                                                                                                                                                                                                                                       |                                                                                                                                                                                                                                                              |
| `failed-domain-events`                                                                                              | `FAILED_DOMAIN_EVENTS_TRANSPORT_DSN`              | none                                                             | not consumed automatically                                                                                                                                                                                                                                                                       |                                                                                                                                                                                                                                                              |

Publishing side: `ResilientAsyncEventDispatcher` never throws; on failure it logs and emits
`SqsDispatchFailureMetric`. This swallowing of broker errors is incompatible with an outbox design and is
reworked in S14.3 (the outbox write is part of the aggregate transaction).

Domain events available as the `user.events.v1` payload (`src/User/Domain/Event/`): `UserRegistered`,
`UserConfirmed`, `UserUpdated`, `UserDeleted`, `EmailChanged`, `PasswordChanged`,
`PasswordResetRequested/Confirmed/EmailSent`, `ConfirmationEmailSent`, `SignInFailed`, `UserSignedIn`,
`AccountLockedOut`, `EmailChangeRequested`, session, refresh-token, recovery-code and two-factor events (23 concrete classes, plus
`OAuthUserCreatedEvent`, `OAuthUserSignedInEvent`, `SocialIdentityLinkedEvent` and `SocialIdentityUnlinkedEvent` in `src/OAuth/Domain/Event/`). Payloads carry e-mail addresses; the gateway
contract must decide which events and which fields are published (open question OQ-1).

## 6. Mongo and AWS touchpoints (blast radius)

Source (36 files, `grep -rlin 'mongo\|DocumentManager\|ODM' src`): `src/Internal/HealthCheck/Infrastructure/EventSubscriber/DBCheckSubscriber.php`,
`src/OAuth/Domain/Entity/SocialIdentity.php` (docblocks), the five adapters, four OAuth DoctrineTypes,
`MongoDBSocialIdentityRepository.php`, `MongoDBUnlinkedSocialIdentityRepository.php`,
`src/Shared/Application/EventListener/ProductionSecretsConfigurationListener.php` (refuses prod requests and commands when the `MONGODB_URL` password is empty or the committed `secret`),
`src/Shared/Infrastructure/DoctrineType/DomainUuidType.php`,
`src/Shared/Infrastructure/Fixture/Seeder/SchemathesisOAuthSeeder.php`,
`src/User/Application/Provider/UserCollectionProvider.php` (docblock), `PendingTwoFactor.php`,
`User.php` (docblocks), `BackfillUserNormalizedEmailsBackfiller.php`,
`BackfillSocialAccountsHasPasswordBackfiller.php`, `EncryptPlaintextTwoFactorSecretsBackfiller.php`,
`AssertPasskeyProductionReadinessCommand.php`, `AvatarUrlHydrationListener.php`,
`AttachLoadTestAccessTokensCommand.php`, `CachedUserRepository.php`, `MongoDBWriteResultCounter.php`, and
the nine `MongoDB*Repository` classes of the User context (eleven with the two of the OAuth context).

Config and tooling: `config/packages/doctrine_mongodb.yaml`, `config/bundles.php`, `config/services.yaml`
(repository aliases lines 398 to 439, `Aws\Sqs\SqsClient` lines 635 and 790 to 809, EMF wiring lines 348 to 373,
Kafka producer wiring lines 101 to 138), `config/packages/api_platform.yaml` (comment), `Makefile` (`setup-test-db`, `setup-load-test-db`,
`load-fixtures`, `reset-db`, `doctrine-migrations-*` echo targets, `behat`/`start` service lists),
`docker-compose.yml`, `docker-compose.load-tests.yml`, `docker-compose.override.yml` (LocalStack),
`infrastructure/docker/php/docker-entrypoint.sh` (waits on `doctrine:mongodb:mapping:info`),
`infrastructure/docker/php/init-aws.sh`, `tests/Load/run-worker-memory-soak.sh`.

Tests: 102 files under `tests/` and `features/` reference ODM or MongoDB at `7b81574` (73 at the earlier
`f3ceda7` baseline). Counted with
`grep -rlE 'Doctrine\\ODM|[dD]ocumentManager|DocumentRepository|MongoDB|mongodb|\bODM\b' tests features | grep -v -e tests/Load/results -e pnpm-lock`
(the generated `tests/Load/results` and the lockfile `tests/Load/pnpm-lock.yaml` are excluded). Breakdown:
32 repository unit tests (15 `MongoDB*` tests and test cases and 13 `CachedUserRepository*` tests, all under
`tests/Unit/User/Infrastructure/Repository/`, plus 4 under `tests/Unit/OAuth/Infrastructure/Repository/` for
the social-identity and unlinked-identity repositories); 6 adapter unit files (5 adapter tests plus
`OAuthInfrastructureTestCase`); 9 DoctrineType unit tests (7 OAuth, 2 shared); 11 command unit files under
`tests/Unit/User/Infrastructure/Command/` (6 for the normalized e-mail backfill and `ArrayCursor`, 2 for the
has-password backfill, 2 for the 2FA secret encryption backfill, 1 `AssertPasskeyProductionReadinessCommandTestCase`);
10 other unit tests (2 fixture commands, the Schemathesis OAuth seeder test, `PasswordResetTokenHashingTest`,
the unit `DBCheckSubscriberTest`, `EnvironmentKernelTest`, `DocumentDbTlsRuntimeConfigTest`,
`ProductionSecretsWiringTest`, `ProductionSecretsConfigurationListenerTest`, `AvatarUrlHydrationListenerTest`);
14 integration files (8 under `tests/Integration/Auth`, among them the passkey tests; 3 repository tests
under `tests/Integration/User/Infrastructure/Repository` including the supersede and passkey record-usage
tests; the passkey readiness command test; `UserIntegrationTestCase`; the `DBCheckSubscriber` test); 13 Behat
support files (6 under `tests/Behat/UserContext`, 3 under `UserGraphQLContext`, 2 under `OAuthContext`,
`HealthCheckContext` and `EnvironmentKernel` with the `doctrine_mongodb.odm.default_connection`
replacement); and 7 others (3 feature files, the Bats test `tests/CLI/bats/make_general_tests.bats`, the
GraphQL memory test case, `tests/Load/run-worker-memory-soak.sh` and `tests/Load/reset-load-test-state.sh`).
These sum to 102.

AWS: `aws/aws-sdk-php`, `symfony/amazon-sqs-messenger`, `symfony/amazon-mailer` in `composer.json`;
`Aws\Sqs\SqsClient` services; `BrokerCheckSubscriber`; EMF classes; `AWS_*` env keys; LocalStack in
`docker-compose.override.yml`; the `Aws` layer in `deptrac.yaml` (protected); the S3 avatar client of F15; `publish-poc-images.yml`
(protected) and the POC publisher scripts and docs.

## 7. Findings: where the org text and the code differ

| ID  | Finding                                                                                                                                                                                                                                                                                       | Effect on the plan                                                                                                                                                                                               |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | No version column exists; the CAS is a guarded atomic write (3.5)                                                                                                                                                                                                                             | S33.8 implements `UPDATE ... WHERE <guard>`; no `version` column is added unless S21.3 shows a need                                                                                                              |
| F2  | The partial unique index is a non-empty filter, not a soft-delete filter (3.6)                                                                                                                                                                                                                | S33.6 AC replaces the soft-delete scenario with an empty-value scenario; see `epics.md`                                                                                                                          |
| F3  | The `/healthz` route is allow-listed but missing (section 4)                                                                                                                                                                                                                                  | S14.1 adds the route                                                                                                                                                                                             |
| F4  | API Platform ORM paginator is not used here (`doctrine: false`, `ArrayPaginator`)                                                                                                                                                                                                             | S21.5 for user-service covers prepared statements, the Pooler and login isolation; the paginator case is recorded as not applicable                                                                              |
| F5  | Org strategy says E33 is 3 to 4 engineer-weeks; `epics.md` plans 43 engineer-days for E33 (about 8.6 weeks)                                                                                                                                                                                   | bottom-up estimate in `epics.md` section "Estimate reconciliation"; S21.6 must reconcile                                                                                                                         |
| F6  | `ClientManager::remove` leaves orphan tokens (no referential integrity)                                                                                                                                                                                                                       | `US-ADR-2` chooses `ON DELETE CASCADE` and S33.1 pins the observable behaviour                                                                                                                                   |
| F7  | Org S14.7 names chart, values, Tilt, route file and CORS but not `ci.yml`, `publish.yml`, `promote.yml` nor the retirement of `publish-poc-images.yml` and the POC scripts                                                                                                                    | included as tasks of S14.7 and S14.13 (strategy 4.2 requires the workflows)                                                                                                                                      |
| F8  | The failing-subscriber policy of `DomainEventMessageHandler` (log, metric, acknowledge) means a subscriber error is not retried today                                                                                                                                                         | S14.2 must decide per subscriber: idempotent and retryable, or best effort (metrics, cache)                                                                                                                      |
| F9  | `database-migrations`, `query-performance-analysis` and `cache-management` skills still describe MySQL/ULID or ODM details                                                                                                                                                                    | listed in the skill triage as stale; updating `.claude/**` is a maintainer action, not part of this planning PR                                                                                                  |
| F10 | A failed ORM `flush()` closes the `EntityManager`; ODM code recovers with `detach`/`clear`                                                                                                                                                                                                    | in FrankenPHP worker mode and Messenger consumers the manager must be reset (`US-ADR-8`)                                                                                                                         |
| F11 | The plugin profile `.claude/php-sdlc.yml` records `persistence.mapper: doctrine-odm`, `engine: mongodb` and `capabilities.observability_emf: true`                                                                                                                                            | steering file; reported to maintainers in S33.10 and S14.4, not edited here                                                                                                                                      |
| F12 | Org S21.3 AC 2 names "a ULID and a UUID custom type"; user-service has no ULID Doctrine type (ULIDs are generated by `UlidIdFactory` and stored as plain strings); the five types are `domain_uuid`, three list types and `oauth_provider`                                                    | S21.3 AC here uses a UUID and a scope list; recommend the org text be amended (independent review IR-U13)                                                                                                        |
| F13 | The transactional outbox of org S14.3 needs the aggregates in PostgreSQL, which only S33.4 delivers; the org lists S14.3 as wave 4 beside S33.4 with no dependency on it                                                                                                                      | S14.3 takes S33.4 as a repo-level extra dependency (slides to wave 5, no critical-path effect); recommend the org dependency be added (IR-U03)                                                                   |
| F14 | `ON DELETE CASCADE` for client tokens (`US-ADR-2`) is a deliberate behaviour change if B19 shows that tokens of a removed client still validate on ODM today                                                                                                                                  | B19 is observed first (T33.1.8); a difference becomes an explicit, maintainer-approved exception to US-NFR-2 (OQ-7), never a silent pinning-test edit (IR-U02)                                                   |
| F15 | `aws/aws-sdk-php` is still used after SQS and SES go: `S3AvatarStorage` and `S3ClientFactory` build an `Aws\S3\S3Client` for the avatar bucket, so the org rule "no AWS SDK" (US-NFR-10) and the removal in S14.5 need a decision (OQ-8)                                                      | S14.5 removes the SQS and SES packages; whether the S3 client stays is OQ-8, default keep it for the S3 factory only with an exact-path exception in `no-aws-check`                                              |
| F16 | Account notifications already reach the company Kafka topic `notifications` through a Redis relay transport pair (`notification-events`, `failed-notification-events`) and a direct `ext-rdkafka` producer, not through the outbox the org plan assumes                                       | S14.3 maps both transports onto the shared Kafka transport and the outbox and drops the Redis relay; the topic is outside the `user.` prefix, so the `kafka.acls` write grant is an explicit platform dependency |
| F17 | Research claimed `CachedUserRepository` was unchanged by the move; it uses `DocumentManager::contains`, `find` and `getUnitOfWork()->getOriginalDocumentData()`. `AvatarUrlHydrationListener` is an ODM `postLoad` listener and `app:passkey:assert-production-readiness` lists Mongo indexes | ported in S33.4 (cache decorator and listener) and S33.3 (readiness command)                                                                                                                                     |

## 8. Spike-sized unknowns (resolved by E21 and E28 slices)

1. PgBouncer transaction mode with `pdo_pgsql` prepared statements and Doctrine Migrations tooling
   (does the migrator take a session-level lock?). Resolved by S21.5.
2. PHP OpenFeature provider choice (native GO Feature Flag provider or OFREP) and warm-worker latency
   under 50 ms. Resolved by S28.2, recorded by S28.5 in bootstrap-infrastructure.
3. Prometheus storage in FrankenPHP worker threads (APCu) and in CLI consumers (Valkey storage or OTLP).
   Decided inside S14.4 with a one-day spike task.
4. Whether A1 is true (no live DocumentDB, SQS or ElastiCache). Recorded by S30.3 in
   bootstrap-infrastructure; S14.11, S33.11 and S33.12 are conditional on A1-false but their tooling is
   built unconditionally because the export tool is also the safest way to seed a fixture store.

## 9. Sources read for this file

Code and config listed above; `AGENTS.md`, `CLAUDE.md`, `.claude/php-sdlc.yml`, `.claude/skills/**`,
`specs/autonomous/20260607-154408-bmad-fr-nfr-reviewer-system-design-patterns/**` (bundle depth
reference), `specs/security-322-recovery-code-unsalted-sha256/**`, and the org bundle named above.
