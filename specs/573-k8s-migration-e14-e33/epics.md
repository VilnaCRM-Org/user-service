# Epics and stories: user-service E14, E33 and the E21 and E28 slices

Bundle: `specs/573-k8s-migration-e14-e33/` · Predecessors: `prd.md`, `architecture.md` · Org source:
`specs/issue-307-k8s-native-platform/epics.md` in VilnaCRM-Org/bootstrap-infrastructure#311.

Story ids, titles, sizes, dependencies and traces are inherited from the org file. Each story is expanded
into repo tasks `T<epic>.<story>.<n>` with concrete files, make targets and tests. Paths are relative to
the repository root. "New" marks a file or make target that does not exist today. Commands run only through
`make` (container rules of `AGENTS.md`). Agent steering files (`AGENTS.md`, `CLAUDE.md`, `.claude/**`) are
never edited by a story; stale skills are reported to maintainers instead.

Conventions for every story (not repeated below):

- Definition of done: `make ci` green; unit coverage stays 100 percent; Infection MSI stays 100;
  PHPInsights 100/94/100/100; Deptrac 0; Psalm 0; `documentation-sync` applied (`docs/`, `README.md`,
  `.github/openapi-spec`, `.github/graphql-spec` unchanged unless the API changes, which it must not).
- Commit and PR title: `type(#<issue>): subject` with the epic issue (`#572` for E33 and the E21 slice,
  `#573` for E14 and the E28 slice unless a more specific issue exists), one PR at a time.
- A task that touches `deptrac.yaml`, `psalm.xml`, `phpinsights*.php`, `infection.json5`, `phpmd*.xml`,
  `.php-cs-fixer.dist.php`, `.github/CODEOWNERS`, `publish-poc-images.yml` or `scripts/poc_image_publisher.py`
  is marked **[protected]** and goes to a maintainer under the `approved-config-change` label.
- "Pinning suite" is the behaviour suite of S33.1 (appendix A).
- Parity rule (`US-NFR-15`, `US-NFR-16`): the Kubernetes delivery gives the same or better capability than the AWS delivery it replaces. A deployed subset of a suite never replaces the full suite that ran before; the test-gate map in section 3 names every binding lane, and section 7 traces every audit row to a story, a task or a signed residual. Org sources: `parity-matrix.md`
  and the decisions P-D1 to P-D10 of 2026-12-07.
- New directories: no new class-type directory under `src/` is proposed. The plan does create directories
  that are not class-type directories: `migrations/` (Doctrine Migrations default), `deploy/**` and
  `contracts/` (strategy 4.2 layout), and the test directories
  `tests/Integration/{Support,Persistence,Concurrency,Messaging,Migration,OAuth}` and
  `tests/Unit/Architecture`. Each story that first creates one
  names it in its PR description for maintainer acknowledgement (independent review IR-U10).

## Section 1. P0 slices (E21 and E28), wave plan P0

These stories live on throwaway slice branches (`spike/<story>`); only their written results and any
reusable test code are merged. Results are recorded in the S21.6 and S28.5 reports of
bootstrap-infrastructure and summarized on #572 and #573.

### S21.1 PostgreSQL 19 compose and CI slices for both PHP services

Org: 2 days · P0 wave 1 · Depends on: none · Human-only: no · Traces: FR-65 · Repo req: US-FR-30 (contributes to US-FR-13)

Grounding: today `docker-compose.yml` service `database` is `mongo:8.0`; `make start`, `behat` and the load-test targets start `php database redis mailer localstack kafka`, and `.github/workflows/infection.yml` starts `php database redis mailer localstack`.

| Task                                                                                                                                                        | Files and commands                                                                                          | Verify                                                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| T21.1.1 Replace `database` by `postgres:19` with `pg_isready` healthcheck, volume and `DATABASE_URL`; keep service name `database` so make lists stay valid | `docker-compose.yml`, `docker-compose.override.yml`, `.env`, `.env.test`                                    | `make start` healthy                                     |
| T21.1.2 Install `pdo_pgsql`; add `doctrine/doctrine-bundle` and `doctrine/doctrine-migrations-bundle`                                                       | `Dockerfile` (`install-php-extensions pdo_pgsql`), `composer.json`, `config/bundles.php`                    | `make build`, `composer-validate`                        |
| T21.1.3 Minimal `doctrine.yaml` mapping the slice entities (User, PendingTwoFactor, AuthRefreshToken, RecoveryCode, AccessToken, RefreshToken, Client)      | `config/packages/doctrine.yaml`, `config/doctrine/**/*.orm.xml` (slice)                                     | `bin/console doctrine:schema:validate` via `make` target |
| T21.1.4 Guard job that fails when the slice still references MongoDB or LocalStack                                                                          | `Makefile` target `no-legacy-store-check` (new, grep over compose, workflows, `.env*`), slice workflow step | job red on a planted `mongo` reference                   |
| T21.1.5 Slice smoke: `make setup-test-db` creates the schema, `make integration-tests` runs the slice tests                                                 | `Makefile` `setup-test-db` slice variant                                                                    | CI compose smoke green                                   |

AC: Given the slice branch, When `make` starts compose, Then PostgreSQL 19 is the database and the slice
tests run on it. Given a MongoDB container still referenced, When CI runs, Then the job fails.

### S21.2 Partial unique index and TTL replacement

Org: 3 days · P0 wave 2 · Depends on: S21.1 · Human-only: no · Traces: FR-65 · Repo req: US-FR-31 (contributes to US-FR-23, US-FR-24)

Grounding: Mongo index is unique on `normalizedEmail` with filter exists and greater than empty string;
`pending_two_factor.expiresAt` has `expireAfterSeconds=0`; `consumeIfActive` re-checks expiry.

- **Task:** T21.2.1 Declare `uniq_users_normalized_email` partial index in the User ORM mapping and its migration; map `UniqueConstraintViolationException` to `DuplicateEmailException` by constraint name
  - Files: `config/doctrine/User/User.orm.xml`, `migrations/Version*.php`, slice repository
  - Verify: integration test: second insert with same normalized e-mail rejected; two empty values accepted; e-mail differing only by case/space rejected
- **Task:** T21.2.2 Implement cleanup command and prove `consumeIfActive` on expired and live rows
  - Files: `src/User/Infrastructure/Command/CleanupExpiredPendingTwoFactorCommand.php` (new)
  - Verify: integration test: expired removed, live untouched, boundary `expires_at == now` still consumable
- **Task:** T21.2.3 Prototype the Valkey alternative (`GETDEL`, `HINCRBY`, TTL) for comparison only
  - Files: slice branch
  - Verify: table in the result note: correctness, failure modes, loss behaviour
- **Task:** T21.2.4 Record decision for OQ-2 and the `US-ADR-5` confirmation
  - Files: S21.6 report
  - Verify: reviewed by maintainers

AC: Given two users with one normalized e-mail, When the second insert runs, Then the partial unique index
rejects it and empty values are excluded (this repository has no soft-delete; the org soft-delete wording is
replaced by the empty-value rule, finding F2). Given an expired pending 2FA row, When the cleanup runs, Then
it is gone and a live row is untouched.

### S21.3 Compare-and-swap, OAuth adapters and custom types

Org: 3 days · P0 wave 2 · Depends on: S21.1 · Human-only: no · Traces: FR-65 · Repo req: US-FR-32 (contributes to US-FR-25)

| Task                                                                                                                                                    | Files                                                                                                                            | Verify                                                                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| T21.3.1 Port `markAsRotatedIfActive` and `markAsUsedIfUnused` to `UPDATE ... WHERE guard` with affected rows                                            | slice `DoctrineAuthRefreshTokenRepository`, `DoctrineRecoveryCodeRepository`                                                     | two-process race test: exactly one wins (barrier file, two PHP processes, two connections)     |
| T21.3.2 Port `AccessTokenManager` and `RefreshTokenManager` (FK `SET NULL`, `clearExpired` count, `persist_access_token` flag)                          | `src/OAuth/Infrastructure/Adapter/*` slice copies                                                                                | adapter integration tests; Behat `features/oauth.feature` refresh-token scenarios on the slice |
| T21.3.3 Add the DBAL twins `DomainUuidDbalType` and `OAuth2ScopeDbalType` beside the ODM types (UUID and jsonb; same type names, ODM classes untouched) | `src/Shared/Infrastructure/DoctrineType/DomainUuidDbalType.php`, `src/OAuth/Infrastructure/DoctrineType/OAuth2ScopeDbalType.php` | round trip equal; malformed UUID rejected; non-array scope rejected                            |
| T21.3.4 Record for each guard whether a version column was needed (expected: none)                                                                      | S21.6 report                                                                                                                     | finding F1 confirmed or reversed                                                               |

AC: Given two writers on one row, When both update with the same guard, Then exactly one succeeds and zero
affected rows is the conflict. Given a UUID and a scope list, When values round-trip, Then they compare
equal and a malformed value is rejected (the org AC names a ULID type, which user-service does not have,
finding F12).

### S21.5 ORM paginator and prepared statements behind PgBouncer

Org: 3 days · P0 wave 4 · Depends on: S21.2, S21.3, S21.4 (core-service), S25.3 · Human-only: no · Traces:
FR-65, FR-14 · Repo req: US-FR-33 (contributes to US-FR-26)

Grounding: user-service does not use the API Platform ORM paginator (`doctrine: false`,
`UserCollectionProvider` returns `ArrayPaginator`), so that sub-case is recorded as not applicable.

| Task                                                                                                                                                                                                                             | Files                                                                    | Verify                                                                                |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------- |
| T21.5.1 Add a compose profile `pooler` (PgBouncer, transaction mode, prepared statements allowed per the S25.3 settings) in front of `database`                                                                                  | `docker-compose.override.yml` (profile), `Makefile` `pg-pooler-up` (new) | slice suites pass through it                                                          |
| T21.5.2 Run the slice suites in the cluster through the Pooler of S25.3 with the `users` login                                                                                                                                   | slice values, CI job                                                     | suite green; prepared statements and pagination of `UserCollectionProvider` unchanged |
| T21.5.3 Determine whether `doctrine:migrations:migrate` takes a session-level lock behind the Pooler (inspect `pg_locks`) and confirm the lock behaviour as evidence for org decision C4 (the Job always uses `-rw`, `US-ADR-7`) | slice note                                                               | recorded                                                                              |
| T21.5.4 Prototype the static check for forbidden session constructs                                                                                                                                                              | `scripts/pg_pooler_check.py` (new, slice)                                | fixtures fail as expected (finalised in S33.9)                                        |
| T21.5.5 Login isolation: `users` login connecting to database `core` is refused                                                                                                                                                  | slice job                                                                | connection refused                                                                    |

AC: Given the Pooler in transaction mode, When both slices run, Then prepared statements and pagination pass
with no session state. Given the `users` login, When it connects to `core`, Then the connection is refused.

### S28.2 PHP OpenFeature provider

Org: 2 days · P0 wave 2 · Depends on: S28.1 · Human-only: no · Traces: FR-52 · Repo req: US-FR-34 (contributes to US-FR-10)

| Task                                                                                                              | Files                                                                                              | Verify                                         |
| ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| T28.2.1 Add `open-feature/sdk` and evaluate the native GO Feature Flag provider and the OFREP provider on a slice | `composer.json` (slice)                                                                            | both evaluate a boolean flag against the relay |
| T28.2.2 Evaluator wrapper with timeout, memo and default-off on any failure                                       | `src/Shared/Application/Provider/FlagEvaluatorInterface.php` and an Infrastructure adapter (slice) | relay stopped: default returned, no exception  |
| T28.2.3 Latency sample from a warm FrankenPHP worker (100 evaluations)                                            | slice script                                                                                       | p95 under 50 ms                                |
| T28.2.4 Written provider recommendation including PHP 8.4 compatibility and licence (NFR-31)                      | S28.5 record                                                                                       | reviewed                                       |

AC: Given the relay and a PHP slice, When a boolean flag is evaluated, Then the value is returned in under
50 ms from a warm worker. Given the relay down, When the slice evaluates, Then the default off value is
returned and no exception escapes.

## Section 2. E33 Move user-service from Doctrine ODM to Doctrine ORM on PostgreSQL (#572)

Epic goal and org counts: 12 stories, 43 planned engineer-days, phase P3, depends on E21, E25, E30.
Strategy: strangler by service alias. Transitional topology: from S33.3 until S33.10 compose runs both a
`mongodb` service (renamed from `database`) and a PostgreSQL `database` service; S33.4 and S33.5 may be merged
in one PR if a hybrid state (users in PostgreSQL, OAuth tokens still in MongoDB) is awkward to review. ODM stays installed and active until S33.10; the ORM is introduced
beside it (shared `Doctrine\Persistence`), repositories are switched by alias in `config/services.yaml`
(S33.4 and S33.5), and ODM is removed in S33.10. Every story keeps `main` releasable.

### S33.1 Behaviour-pinning tests before the move

Org: 5 days · P3 wave 1 · Depends on: S21.6 · Human-only: no · Traces: FR-66 · Repo req: US-FR-18

- **Task:** T33.1.1 Persistence probe abstraction so one suite runs on either store
  - Files: `tests/Integration/Support/PersistenceProbe.php` (interface), `MongoPersistenceProbe.php` now, `SqlPersistenceProbe.php` in S33.4
  - Verify: suite runs on ODM
- **Task:** T33.1.2 Pin the five League adapters through their interfaces (appendix A, B13 to B19)
  - Files: `tests/Integration/OAuth/Adapter/{Client,AccessToken,RefreshToken,AuthorizationCode}ManagerPinningTest.php`, `CredentialsRevokerPinningTest.php`
  - Verify: green on ODM
- **Task:** T33.1.3 Pin each atomic guard including a two-process race (appendix A, B5 to B10, B25)
  - Files: `tests/Integration/User/Infrastructure/Repository/{AuthRefreshToken,RecoveryCode,PendingTwoFactor,AuthSession}GuardPinningTest.php`
  - Verify: green on ODM, race yields one winner
- **Task:** T33.1.4 Pin repository semantics (appendix A, B1 to B4, B11, B12, B20 to B26)
  - Files: `tests/Integration/User/Infrastructure/Repository/*PinningTest.php`
  - Verify: green on ODM
- **Task:** T33.1.5 Pin type round trips (B18, B21, B22, B34)
  - Files: `tests/Integration/Persistence/TypeRoundTripPinningTest.php`
  - Verify: green on ODM
- **Task:** T33.1.6 Tag the Behat scenarios that exercise the pinned flows and make them selectable
  - Files: `features/oauth.feature`, `token_refresh.feature`, `two_factor_auth.feature`, `session_lifecycle.feature`, `password_reset.feature`, `oauth_social.feature`, `user_operations.feature` (tags `@pinned-persistence`), `Makefile` target `behat-pinned` (new)
  - Verify: `make behat-pinned` green
- **Task:** T33.1.7 Mutation evidence: break four behaviours on a scratch branch (drop the revoked guard, remove unlinking in `clearExpired`, make `list` any-of, drop the expiry predicate) and show the suite fails
  - Files: PR description
  - Verify: four red runs recorded
- **Task:** T33.1.8 Observe B19 (orphan tokens after client removal) and B23 (invalid id lookup) on ODM and record the result as the pinned truth; if the truth is an error, raise it with maintainers before S33.5
  - Files: PR description
  - Verify: decision recorded
- **Task:** T33.1.9 Behat contexts and support classes reach persistence only through repository interfaces or the probe, so S33.4 does not break them (today ODM appears in six `tests/Behat/UserContext/*` files (`DocumentManagerResetter`, its exception, `SessionLifecycleContext`, `SignInSecurityContext`, `TokenResponseContext`, `UserRequestContext`), three
  `tests/Behat/UserGraphQLContext/*` files (`UserGraphQLRequestExecutor`, `UserProfileChangeAssertionContext`, `UserProfileChangeContext`), two `tests/Behat/OAuthContext/*` files (`SocialIdentityContext`, `SocialOAuthContext`), `HealthCheckContext/HealthCheckContext.php` and `Support/EnvironmentKernel.php`); the same applies to the ODM-bound integration tests
  `tests/Integration/Auth/{BcryptCostUpgradeTest,PasskeyAuthEndpointsIntegrationTest,PasskeyGraphQLAuthIntegrationTestCase,PasskeyGraphQLWebauthnIntegrationTest,PasskeyWebauthnRestTestCase,PasswordGrantIntegrationTest}.php`, `tests/Integration/User/UserIntegrationTestCase.php` and
  `tests/Integration/User/Infrastructure/Repository/MongoDB{AuthRefreshTokenSupersede,PasskeyCredentialRecordUsage,UserRepositoryNormalizedEmail}IntegrationTest.php`, which reach persistence only through repository interfaces or the probe; the legacy-document case of the normalized-e-mail test is deleted in S33.4 together with the `$expr` branch (`US-ADR-4`)
  - Files: `tests/Behat/**`, `tests/Unit/Behat/Support/**`, `tests/Integration/**`
  - Verify: `make behat` and `make integration-tests` green on ODM
- **Task:** T33.1.10 Pin the passkey surface (appendix A, B27 to B29): challenge claim (single use, purpose, strict `expires_at > now`, user match, fresh reload), credential `recordUsage` compare-and-swap with detach, unique `credential_id`, `existsByCredentialId`, `deleteByUserId`; the existing `MongoDBPasskeyCredentialRecordUsageIntegrationTest` becomes probe-based
  - Files: `tests/Integration/User/Infrastructure/Repository/{PasskeyChallenge,PasskeyCredential}PinningTest.php`
  - Verify: green on ODM; a mutated claim predicate fails
- **Task:** T33.1.11 Pin the e-mail change request (B30): consume by confirmation and by cancellation token returns the row once (two-process race), one pending request per user (a newer one replaces the older), newest first, `deleteByUserId`, expiry left to the caller
  - Files: `tests/Integration/User/Infrastructure/Repository/EmailChangeRequestPinningTest.php`
  - Verify: green on ODM
- **Task:** T33.1.12 Pin social link and unlink (B31, B32) and the refresh-token supersede (B33): first tombstone wins, `removeAndRecordUnlink` and `saveAndForgetUnlink` leave no identity without its tombstone, duplicate-key outcomes (`ProviderAlreadyLinkedException`, `ProviderAccountAlreadyLinkedException`, `SocialIdentityNotFoundException` on a lost race), `findByUserId`
  oldest first, `supersedeActiveBySessionId`
  - Files: `tests/Integration/OAuth/Infrastructure/Repository/{SocialIdentityLinking,UnlinkedSocialIdentity}PinningTest.php`, `tests/Integration/User/Infrastructure/Repository/AuthRefreshTokenSupersedePinningTest.php`
  - Verify: green on ODM

AC: Given the current ODM code, When the pinning tests run, Then they pass. Given a changed behaviour after
the move, When the same tests run, Then they fail (T33.1.7).

### S33.2 Schema design and conventions

Org: 3 days · P3 wave 2 · Depends on: S33.1 · Human-only: no · Traces: FR-66 · Repo req: US-FR-19

- **Task:** T33.2.1 Confirm the table design of `architecture.md` section 3 (15 document tables, the three new `users` columns, `credential_id` width, `passkey_challenges` index order) against factories, fixtures and tests (id widths, `user_id` as non-UUID subject)
  - Files: `docs/design-and-architecture.md` (new section)
  - Verify: reviewed
- **Task:** T33.2.2 Query-to-index table: every repository method and adapter query mapped to an index (skill `query-performance-analysis`, adapted for PostgreSQL)
  - Files: same document
  - Verify: every query has an index or a documented scan on a tiny table
- **Task:** T33.2.3 Decide repo OQ-3 (foreign keys; not the org OQ-3 on malformed cursors) and the redundant `social_identities(user_id)` index; the client reference of access tokens and codes has no foreign key (OQ-7 option A)
  - Files: same document
  - Verify: decision recorded
- **Task:** T33.2.4 Tenant-key review: every table with per-user data has an indexed user-id column usable as distribution key (`auth_refresh_tokens` gets `user_id` copied from its session; the OAuth tables keep `user_identifier`, the e-mail, and `oauth2_refresh_tokens` has none, a recorded exception of `architecture.md` section 3); no table keyed by a customer tenant
  - Files: same document
  - Verify: checklist signed

AC: Given the design, When reviewed, Then every collection has a table, a key and an index plan. Given a
table keyed by a customer tenant, When reviewed, Then it is rejected.

### S33.3 Entities and expand-only migrations

Org: 5 days · P3 wave 3 · Depends on: S33.2 · Human-only: no · Traces: FR-66 · Repo req: US-FR-20

- **Task:** T33.3.1 Dependencies and extension; compose transitional topology: `database` becomes `postgres:19` with `pg_isready`, the MongoDB service is renamed `mongodb`, and every `MONGODB_URL` host and the `mongosh` exec target follow; service lists gain `mongodb`
  - Files: `composer.json`, `composer.lock`, `Dockerfile` (`pdo_pgsql`, all stages), `config/bundles.php`, `docker-compose.yml`, `docker-compose.override.yml`, `docker-compose.load-tests.yml`, `.env`, `.env.test`, `.env.load_test`, `Makefile`, `.github/workflows/infection.yml`, `tests/Unit/Config/ProductionSecretsWiringTest.php` (host in the committed `MONGODB_URL` assertion
    becomes `mongodb`)
  - Verify: `make composer-validate`, `make build`, `make start` healthy
- **Task:** T33.3.2 Doctrine configuration: DBAL url, `serverVersion`, timeouts, three mapping roots, and the five custom types as new DBAL twin classes beside the ODM ones: `DomainUuidDbalType` in `src/Shared/Infrastructure/DoctrineType/`, and `OAuth2ScopeDbalType`, `OAuth2GrantDbalType`, `OAuth2RedirectUriDbalType` and `OAuthProviderDbalType` in
  `src/OAuth/Infrastructure/DoctrineType/`, registered in `doctrine.yaml` under the same type names (`domain_uuid`, `oauth2_scope`, `oauth2_grant`, `oauth2_redirect_uri`, `oauth_provider`), with unit tests; the ODM classes stay registered in `doctrine_mongodb.yaml` until S33.10 (`US-ADR-1`, `US-ADR-7`); enable the Messenger middlewares `doctrine_ping_connection`,
  `doctrine_close_connection` and `doctrine_transaction` (`US-ADR-8` (c))
  - Files: `config/packages/doctrine.yaml`, `config/packages/doctrine_migrations.yaml`, `.env` (`DATABASE_URL`), the five `*DbalType.php` classes, their tests under `tests/Unit/{Shared,OAuth}/Infrastructure/DoctrineType/`, `config/packages/messenger.yaml`
  - Verify: container boots; `make unit-tests`
- **Task:** T33.3.3 Fifteen `*.orm.xml` mappings and the superclass (16 files), one per `config/doctrine/**/*.mongodb.xml` sibling, including `EmailChangeRequest`, `PasskeyChallenge`, `PasskeyCredential`, `UnlinkedSocialIdentity` and the `User` fields `hasPassword`, `pendingEmail`, `avatarKey`
  - Files: `config/doctrine/User/*.orm.xml`, `config/doctrine/OAuth/Domain/{SocialIdentity,UnlinkedSocialIdentity}.orm.xml`, `config/doctrine/OAuth/League/*.orm.xml`
  - Verify: `doctrine:schema:validate` clean
  - Extra fields: the `User` mapping gains `emailChangeSeq` (`email_change_seq bigint NOT NULL DEFAULT 0`) and the `EmailChangeRequest` mapping `requestSeq` (`request_seq bigint NOT NULL DEFAULT 0`, reintroduced in round 35 for the cancel and confirm guard), for the stale-event rule of T14.2.3 (US-ADR-19); the ODM mappings stay unchanged (a Mongo counter has no row lock and the import
    resets it), so pre-cutover events carry no sequence and read as 0.
- **Task:** T33.3.4 Initial migration (expand-only: create tables, indexes, constraints)
  - Files: `migrations/Version<timestamp>Initial.php`
  - Verify: migrates a clean PG 19 database
  - The initial migration creates `users.email_change_seq` as `NOT NULL DEFAULT 0` and `email_change_requests.request_seq` as `NOT NULL DEFAULT 0` (both pass the lint of T33.3.5); the T33.11 import leaves the counter at 0, so a legacy event is processed until a real request has incremented it.
- **Task:** T33.3.5 Migration lint: reject drops, renames, narrowing type changes and added NOT NULL without default
  - Files: `scripts/migration_lint.py` (new), `Makefile` `migration-lint` (new), CI step
  - Verify: fixtures: a contract step in the same release fails
- **Task:** T33.3.6 Real migration targets replacing the MongoDB echo targets; `setup-test-db`, `setup-load-test-db`, `load-fixtures`, `reset-db` also run `doctrine:migrations:migrate` on PostgreSQL; their `doctrine:mongodb:schema:*` steps stay until T33.10.2
  - Files: `Makefile`, `tests/CLI/bats/make_general_tests.bats` (assertion on the removed note)
  - Verify: `make setup-test-db` creates all tables
- **Task:** T33.3.7 Domain docblocks "for Doctrine ODM hydration" updated; no attributes added
  - Files: `src/User/Domain/Entity/User.php`, `PendingTwoFactor.php`, `src/OAuth/Domain/Entity/SocialIdentity.php`
  - Verify: `make deptrac` green
- **Task:** T33.3.8 Schema integration test
  - Files: `tests/Integration/Persistence/SchemaTest.php`
  - Verify: all 15 document tables, FKs and indexes asserted from `information_schema` and `pg_indexes`; S14.2 extends the test with `processed_messages`, `mail_deliveries`, `mail_relay_state` and `confirmation_intent_heads`, S14.3 with `outbox_messages`
- **Task:** T33.3.9 Port `app:passkey:assert-production-readiness` from MongoDB index listing to a PostgreSQL assertion (`pg_indexes`: unique `credential_id`, the `passkey_challenges` expiry index) and add a non-committed `DATABASE_URL` password to `PASSKEY_CI_PRODUCTION_ENV`, create or alter that PostgreSQL login in `passkey-ci-production-readiness` through `$(DOCKER_COMPOSE)
exec -T database psql` (beside the `mongosh` step), and run `doctrine:migrations:migrate` in the prod env before the assertion; `MONGODB_URL` and the `mongosh` user creation stay until T33.10.6 because ODM and `ProductionSecretsConfigurationListener` still read it in prod
  - Files: `src/User/Infrastructure/Command/AssertPasskeyProductionReadinessCommand.php`, `Makefile` (line 50, lines 476 to 479 and lines 484 to 493; `passkey-production-readiness` also runs `doctrine:migrations:migrate` in the prod env before the assertion), `tests/Unit/User/Infrastructure/Command/AssertPasskeyProductionReadinessCommandTestCase.php`,
    `tests/Integration/User/Infrastructure/Command/AssertPasskeyProductionReadinessCommandIntegrationTest.php`
  - Verify: passkey readiness make target green on PG

AC: Given a clean database, When migrations run, Then all tables exist. Given a migration that drops a
column used by the previous release, When reviewed, Then it is rejected (T33.3.5).

### S33.4 Eleven repositories ported

Org: 5 days · P3 wave 4 · Depends on: S33.3 · Human-only: no · Traces: FR-66 · Repo req: US-FR-21

Org title kept; at `7b81574` the tree has eleven repositories (nine in the User context, two in OAuth). New class names replace the `MongoDB` prefix with `Doctrine` (the `Orm` prefix is avoided to keep names
stable if the mapper changes); directory unchanged (`src/*/Infrastructure/Repository/`).

- **Task:** T33.4.1 `DoctrineUserRepository`: `ServiceEntityRepository`, normalize on save, `IN` and case-insensitive finders on `normalized_email`, batch persist per `USER_INSERT_BATCH_SIZE` in one transaction per batch, `deleteAll` as `DELETE`, duplicate mapping by constraint name, `resetManager()` on failure (`US-ADR-8`); drop the legacy `$expr` branch (`US-ADR-4`)
  - Files: `src/User/Infrastructure/Repository/DoctrineUserRepository.php`
  - Verify: pinning B1 to B4, B21 to B24 on PG
- **Task:** T33.4.2 `DoctrineAuthSessionRepository`, `DoctrineAuthRefreshTokenRepository` (every interface method, the guards `markAsRotatedIfActive`, `markGraceUsedIfEligible`, `markAsUsedIfUnused`, `consumeIfActive`, `revokeBySessionId`, `revokeOtherActiveByUserId`, `supersedeActiveBySessionId` and `deleteByUserId` included, as the single statements of `US-ADR-3`; S33.8
  proves them), `DoctrinePasswordResetTokenRepository`, `DoctrinePendingTwoFactorRepository`, `DoctrineRecoveryCodeRepository`, `DoctrineSocialIdentityRepository`
  - Files: same directory and `src/OAuth/Infrastructure/Repository/`
  - Verify: pinning B7 to B12, B20, B26, B31, B32 (social identity) on PG
- **Task:** T33.4.3 Switch aliases and wiring, complete because every guard already exists (T33.4.2, T33.4.9); add `App\User\Application\Provider\UserItemProvider` (existing `Provider` directory, `UserRepositoryInterface::findById`) and set it as provider of the REST `Get`, `Patch`, `Put`, `Delete` and the `Post` `/users/{id}/resend-confirmation-email`, the GraphQL item `Query`
  and every GraphQL mutation that reads the user by `id` (`update`, `delete`, `setPassword`, `resendEmailTo`, `removeAvatar`) in `config/api_platform/resources/User.yaml` (none has a provider today, so the default ODM item provider is used; the avatar upload and removal REST operations set `read: false`, `me` sets `read: false`, and the other mutations take a token or an
  e-mail, so none of them needs it); set `write: false` on the resolver mutations `confirm`, `create`, `resendEmailTo`, `requestPasswordReset` and `confirmPasswordReset`, which lack it and so reach the default ODM persist processor (the other resolver mutations already have it); the OAuth resources already have their own providers; contract snapshots unchanged
  - Files: `config/services.yaml` lines 398 to 439: the nine User-context repositories (the `MongoDBUserRepository` argument block, the `CachedUserRepository` inner service and the eight interface aliases), plus new explicit aliases for `SocialIdentityRepositoryInterface` and `UnlinkedSocialIdentityRepositoryInterface`, which today are auto-aliased by their single
    implementation, `config/api_platform/resources/User.yaml`, `src/User/Application/Provider/UserItemProvider.php`
  - Verify: Behat user flows green
- **Task:** T33.4.4 `SqlPersistenceProbe` so the S33.1 suite runs on PG
  - Files: `tests/Integration/Support/SqlPersistenceProbe.php`
  - Verify: pinning suite green on PG
- **Task:** T33.4.5 Unit tests for the new Doctrine repositories at 100 percent line coverage and MSI 100; the 15 `tests/Unit/User/Infrastructure/Repository/MongoDB*.php` files and the 4 `tests/Unit/OAuth/Infrastructure/Repository/MongoDB*Social*Test*.php` files stay with their classes until T33.10.3; adapt the 13 `CachedUserRepository*` files that reference the ODM or MongoDB
  (14 files exist; `CachedUserRepositoryFindByIdTestCase.php` does not; `CachedUserRepositoryTestCase.php` builds the `DocumentManager` mock)
  - Files: `tests/Unit/**`
  - Verify: `make unit-tests`, `make infection`
- **Task:** T33.4.6 Repository integration tests on PostgreSQL 19, one per repository (eleven)
  - Files: `tests/Integration/User/Infrastructure/Repository/Doctrine*Test.php`, `tests/Integration/OAuth/Infrastructure/Repository/Doctrine{SocialIdentity,UnlinkedSocialIdentity}RepositoryTest.php`
  - Verify: `make integration-tests`
- **Task:** T33.4.7 Grep gate: no ODM query builder or MongoDB operators in `src/`, with an exact-path allow-list of the files that still use the ODM (`src/OAuth/Infrastructure/Adapter/ClientManager.php`, `AccessTokenManager.php`, `RefreshTokenManager.php`, `AuthorizationCodeManager.php` and `CredentialsRevoker.php` until S33.5; the nine
  `src/User/Infrastructure/Repository/MongoDB*Repository.php` files, `src/User/Infrastructure/Command/BackfillSocialAccountsHasPasswordBackfiller.php`, `BackfillUserNormalizedEmailsBackfiller.php` and `EncryptPlaintextTwoFactorSecretsBackfiller.php` until T33.10.3); each of those tasks removes its entries
  - Files: `Makefile` `no-odm-operators-check` (new)
  - Verify: fails on planted fixtures for each pattern of the full list: `->field(`, `$expr`, `updateMany(`, `createQueryBuilder` and quoted `$`-operators (`'$set'`, `'$in'`, `'$type'` and the like, pattern `'\$[a-zA-Z]+'`)
- **Task:** T33.4.8 Worker lifecycle tests: after a failed flush the next call works (`US-ADR-8`)
  - Files: `tests/Integration/Persistence/EntityManagerResetTest.php`; `make memory-tests` ids updated
  - Verify: green
- **Task:** T33.4.9 `DoctrinePasskeyChallengeRepository`, `DoctrinePasskeyCredentialRepository`, `DoctrineEmailChangeRequestRepository`, `DoctrineUnlinkedSocialIdentityRepository` (every interface method, the guards `claimActive`, `recordUsage`, `consumeBy*Token` and the tombstone upsert included, as the single statements of `US-ADR-3`; S33.8 proves them), duplicate mapping by
  constraint name for `SocialIdentity` and the tombstone, `findByUserId` with an explicit `ORDER BY created_at`
  - Files: `src/User/Infrastructure/Repository/`, `src/OAuth/Infrastructure/Repository/`
  - Verify: pinning B27 to B33 on PG
- **Task:** T33.4.10 Port the two ODM-bound classes that the first inventory missed (F17): `CachedUserRepository` (`DocumentManager::contains`, `find`, `getUnitOfWork()->getOriginalDocumentData()` become `EntityManager::contains`, `find`, `getUnitOfWork()->getOriginalEntityData()`) and `AvatarUrlHydrationListener` (ODM `postLoad` becomes an ORM `postLoad` entity listener;
  `avatarUrl` stays transient and is not mapped)
  - Files: `src/User/Infrastructure/Repository/CachedUserRepository.php`, `src/User/Infrastructure/EventListener/AvatarUrlHydrationListener.php`, `config/services.yaml` (line 596), their unit tests, `src/User/Infrastructure/Fixture/Command/AttachLoadTestAccessTokensCommand.php` (`DocumentManager::persist` and `flush` become `AuthSessionRepositoryInterface::save`) and its unit
    test `tests/Unit/DataFixtures/Command/AttachLoadTestAccessTokensCommandTest.php`, `tests/Load/reset-load-test-state.sh` and `tests/Load/run-worker-memory-soak.sh` (add the PostgreSQL reset: drop the schema and run `doctrine:migrations:migrate`; the `doctrine:mongodb:schema:*` lines stay until T33.10.6)
  - Verify: `make unit-tests`, B34 on PG, `make smoke-load-tests`

AC: Given each repository, When its integration tests run, Then they pass on PostgreSQL 19. Given a raw
query using MongoDB operators, When the grep gate runs, Then it fails. Given a malformed cursor on the `UserCollectionProvider` GraphQL cursor collection, When queried, Then the ORM provider returns the same response S33.1 observed today, and never a 500 (US-NFR-2; the org OQ-3 400 rule is a core-service decision).

### S33.5 League OAuth persistence adapters ported

Org: 5 days · P3 wave 5 · Depends on: S33.4 · Human-only: no · Traces: FR-66 · Repo req: US-FR-22

- **Task:** T33.5.1 B18 on the ORM adapters through the DBAL twins of T33.3.2 (null becomes an empty list, a non-array is rejected, an invalid UUID is rejected, the provider accepts a string or a value object); the ODM type classes and their 9 unit tests stay until T33.10.3
  - Files: `tests/Integration/**` (B18 on PG); the twins of T33.3.2
  - Verify: B18 green on the ORM adapters
- **Task:** T33.5.2 `ClientManager`: save with `PreSaveClientEvent`, `find`, `remove`, `list` with jsonb containment (`@>`) for grants, redirect URIs and scopes; `remove` deletes no tokens and no foreign key cascades (B19, OQ-7 option A); removes `ClientManager.php` from the allow-list of T33.4.7
  - Files: `src/OAuth/Infrastructure/Adapter/ClientManager.php`
  - Verify: B16
- **Task:** T33.5.3 `AccessTokenManager`: `persist_access_token` honoured, `clearExpired` single `DELETE` relying on FK `SET NULL`, count returned; a saved token without a user identifier is detached afterwards, as today; removes `AccessTokenManager.php` from the allow-list of T33.4.7
  - Files: `.../AccessTokenManager.php`
  - Verify: B13
- **Task:** T33.5.4 `RefreshTokenManager`, `AuthorizationCodeManager` (refresh after flush), `CredentialsRevoker` (by user identifier and by client, DQL bulk updates, refresh tokens through access tokens); removes `RefreshTokenManager.php`, `AuthorizationCodeManager.php` and `CredentialsRevoker.php` from the allow-list of T33.4.7
  - Files: `.../RefreshTokenManager.php`, `AuthorizationCodeManager.php`, `CredentialsRevoker.php`
  - Verify: B14, B15, B17
- **Task:** T33.5.5 Seed and fixture classes using `DocumentManager`
  - Files: `src/Shared/Infrastructure/Fixture/Seeder/SchemathesisOAuthSeeder.php`, `app:seed-test-oauth-client`
  - Verify: `make setup-test-db`, `make schemathesis-validate`
- **Task:** T33.5.6 Unit tests for the five adapters rewritten (`tests/Unit/OAuth/Infrastructure/Adapter/*`) at 100 percent and MSI 100
  - Files: `tests/Unit/OAuth/Infrastructure/Adapter/**`
  - Verify: `make unit-tests`, `make infection`
- **Task:** T33.5.7 Behat OAuth scenarios and the pinning suite on the adapters
  - Files: `features/oauth.feature`, `oauth_social.feature`, `tests/Behat/OAuthContext/**`
  - Verify: `make behat`, pinning suite green (B19 as observed: no cascade, OQ-7 option A)

AC: Given the pinning tests, When run on the ORM adapters, Then every pinned outcome is preserved (including the B19 client-removal expectations: no cascade, OQ-7 option A). Given a refresh token
reused, When validated, Then it is rejected as before.

### S33.6 Partial unique index on `normalizedEmail`

Org: 2 days · P3 wave 4 · Depends on: S33.3, S33.4 (T33.6.2 and T33.6.3 extend `DoctrineUserRepository` of T33.4.1) · Human-only: no · Traces: FR-66 · Repo req: US-FR-23

- **Task:** T33.6.1 Verify that the `uniq_users_normalized_email` index created by T33.3.3 and T33.3.4 matches the S21.2 design (empty-value rule); add an expand-only corrective migration only if S21.2 changed it
  - Files: `config/doctrine/User/User.orm.xml`, migration
  - Verify: `schema:validate` clean
- **Task:** T33.6.2 Single and batch saves map `uniq_users_normalized_email` violations to `DuplicateEmailException` (mapping added in T33.4.1; this task adds the B1 and B4 assertions on PG)
  - Files: `tests/Integration/User/Infrastructure/Repository/DuplicateEmailMappingTest.php` (new)
  - Verify: single and batch duplicate inserts raise `DuplicateEmailException` on PG (the B1 and B4 pinning stays with T33.4.1)
- **Task:** T33.6.3 Race test: two processes register the same e-mail, one wins, one `DuplicateEmailException`
  - Files: `tests/Integration/User/Infrastructure/Repository/DuplicateEmailRaceTest.php`
  - Verify: green
- **Task:** T33.6.4 Behat: registration with a differently cased duplicate returns the existing error
  - Files: `features/user_operations.feature`
  - Verify: `make behat`

AC: Given two active users with one normalized e-mail, When the second is inserted, Then the index rejects
it. Given an empty normalized e-mail on two rows, When inserted, Then both succeed (replaces the org
soft-delete scenario, F2).

### S33.7 `PendingTwoFactor` TTL replacement

Org: 2 days · P3 wave 4 · Depends on: S33.3, S21.6 (repo adds S14.7 for T33.7.2, the CronJob template; the command can merge first, IR-U04; S33.7 waits for neither S14.2 nor S14.3: T14.3.3 adds the mail purge and the outbox purge to the cleanup values, after S33.7 and S14.2, wave 4, in S14.3, wave 5) · Human-only: no · Traces: FR-66 · Repo req: US-FR-24

| Task                                                                                                                                                                                                                                                    | Files                                                                        | Verify                                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | --------------------------------------------------------- |
| T33.7.1 Cleanup command with bounded batches and a `--before` option                                                                                                                                                                                    | `src/User/Infrastructure/Command/CleanupExpiredPendingTwoFactorCommand.php`  | integration test: expired removed, live kept              |
| T33.7.2 CronJob template and values (`schedule: */5 * * * *`, concurrency forbid) running the two cleanup commands S33.7 owns (T33.7.1, T33.7.4); T14.3.3 adds the mail purge and the outbox purge entries                                              | `deploy/chart/templates/cronjob-cleanup.yaml`, `values.yaml`                 | helm-unittest render test                                 |
| T33.7.3 Remove the TTL indexes of `pending_two_factor` and `passkey_challenges` from the mapping (they never existed in ORM) and note it in `docs/security.md`                                                                                          | docs                                                                         | doc-sync                                                  |
| T33.7.4 `app:cleanup-expired-passkey-challenges` with bounded batches and a `--before` option (removes rows with `expires_at < now() - interval '1 hour'`, consumed or not); `claimActive` keeps `expires_at > now`, so correctness never depends on it | `src/User/Infrastructure/Command/CleanupExpiredPasskeyChallengesCommand.php` | integration test: expired and consumed removed, live kept |

AC: Given an expired row, When the cleanup runs, Then it is removed. Given a live row, When the cleanup
runs, Then it is kept.

### S33.8 Compare-and-swap as `UPDATE ... WHERE version = ?`

Org: 3 days · P3 wave 5 · Depends on: S33.4 · Human-only: no · Traces: FR-66 · Repo req: US-FR-25

Org title kept. Repo reading (finding F1): there is no version column; the compare-and-swap is the guard
form `UPDATE ... WHERE <guard>` of `US-ADR-3` (or `DELETE ... RETURNING`, or `INSERT ... ON CONFLICT DO NOTHING` for the unlink tombstone), with zero affected rows as the conflict.

- **Task:** T33.8.1 Prove that `markAsRotatedIfActive`, `markGraceUsedIfEligible`, `markAsUsedIfUnused` and `consumeIfActive` (implemented in S33.4) are single statements returning affected rows, and fix any that is not
  - Files: the Doctrine repositories
  - Verify: B5, B6, B9, B10
- **Task:** T33.8.2 Prove that `revokeBySessionId`, `revokeOtherActiveByUserId` and `deleteByUserId` (implemented in S33.4) are single bulk statements returning affected rows with the per-class identity-map handling of research 3.5, and fix any that is not
  - Files: same
  - Verify: B7, B8, B24, B25
- **Task:** T33.8.3 No Doctrine repository uses `MongoDBWriteResultCounter`; counts come from `executeStatement`. The class is deleted with the MongoDB repositories in T33.10.3
  - Files: `src/User/Infrastructure/Repository/MongoDBWriteResultCounter.php` (deleted in T33.10.3)
  - Verify: `grep -rn MongoDBWriteResultCounter src` lists only the MongoDB repositories until T33.10.3
- **Task:** T33.8.4 Concurrency tests with N=8 parallel processes against each guard (including `claimActive`, `recordUsage`, `consumeBy*Token` and the supersede)
  - Files: `tests/Integration/Concurrency/*GuardRaceTest.php`
  - Verify: exactly one winner per run, 50 repetitions in CI-stable form
- **Task:** T33.8.5 Retry-after-conflict test: loser re-reads and succeeds on the new state where that is valid
  - Files: same
  - Verify: green
- **Task:** T33.8.6 Prove that the guards added since the first inventory (implemented in S33.4) are single statements returning affected rows, and fix any that is not: `claimActive` and `claimActiveForUser` (`UPDATE ... RETURNING` on id, purpose, `expires_at > now`, `consumed_at IS NULL`), `recordUsage` (compare-and-swap on `credential_record`), `consumeByConfirmationToken`
  and `consumeByCancellationToken` (`DELETE ... RETURNING`), `supersedeActiveBySessionId`, the tombstone `INSERT ... ON CONFLICT DO NOTHING`, and `removeAndRecordUnlink` and `saveAndForgetUnlink` each in one database transaction with the identity-map handling of B24 and B25
  - Files: the Doctrine repositories of S33.4
  - Verify: B27, B28, B30 to B33

AC: Given two concurrent writers, When both update, Then one wins and the other gets the conflict. Given a
retry after a conflict, When it re-reads, Then it succeeds on the new version. Given two concurrent unlinks of one identity, When both insert the tombstone, Then one insert affects one row and the other zero rows.

### S33.9 No session state under the Pooler

Org: 2 days · P3 wave 5 · Depends on: S33.4, S25.3 · Human-only: no · Traces: FR-66 · Repo req: US-FR-26

| Task                                                                                                                                                                                     | Files                                                                                     | Verify                                                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| T33.9.1 Finalise the static check (forbidden: `SET`, `RESET`, `pg_advisory`, `LISTEN`, `NOTIFY`, `PREPARE`, `DECLARE`, temp tables, `search_path`) over `src/`, `migrations/`, `config/` | `scripts/pg_pooler_check.py`, `Makefile` `pg-pooler-check`, wired into `make ci`          | fixture files for every construct fail; clean tree passes |
| T33.9.2 Run `make integration-tests` and `make behat` through the compose Pooler profile                                                                                                 | `docker-compose.override.yml` profile `pooler`, `Makefile` `ci-pooler` (new, nightly job) | green                                                     |
| T33.9.3 Statement timeout and role defaults documented and set in the database init                                                                                                      | `docs/operational.md`, chart values                                                       | verified in S21.5                                         |

AC: Given the Pooler, When the suite runs, Then it passes. Given code using `SET` or an advisory lock, When
the static check runs, Then it fails.

### S33.10 ODM removal and green suites on PostgreSQL 19

Org: 3 days · P3 wave 6 · Depends on: S33.5, S33.6, S33.7, S33.8, S33.9 · Human-only: no · Traces: FR-66 ·
Repo req: US-FR-27, US-FR-8

- **Task:** T33.10.1 Remove ODM and Mongo packages and extension
  - Files: `composer.json`, `composer.lock`, `Dockerfile` (`MONGODB_*` args and pecl block removed from the production and worker stages; kept in dev/test and `legacy_migration` per LT-5), `config/bundles.php`
  - Verify: composer gate over `require` and non-dev lock packages: no `mongodb/*`, `doctrine/mongodb-odm*`, `api-platform/doctrine-odm`, `ext-mongodb`; `mongodb/mongodb` may remain in `require-dev` only while the A1-false tooling of S33.11 exists (`US-ADR-14`)
- **Task:** T33.10.2 Delete mappings and config, the `doctrine:mongodb:*` steps of the `Makefile` setup, fixture, reset and passkey targets
  - Files: `config/doctrine/**/*.mongodb.xml` (16: 15 documents and the superclass), `config/packages/doctrine_mongodb.yaml`, ODM wiring in `config/services.yaml`, `Makefile`
  - Verify: boot clean
- **Task:** T33.10.3 Delete obsolete code: `MongoDB*Repository` x11 with their 15 `tests/Unit/User/Infrastructure/Repository/MongoDB*.php` and 4 `tests/Unit/OAuth/Infrastructure/Repository/MongoDB*Social*Test*.php` files, `MongoDBWriteResultCounter`, the five ODM type classes (`DomainUuidType`, `OAuth2ScopeType`, `OAuth2GrantType`, `OAuth2RedirectUriType` and
  `OAuthProviderType`) with their 9 unit tests, the Backfill command trio, `app:backfill-social-accounts-has-password` and `app:encrypt-plaintext-two-factor-secrets` and their tests (`tests/Unit/User/Infrastructure/Command/{BackfillUserNormalizedEmails*,BackfillSocialAccountsHasPassword*,EncryptPlaintextTwoFactorSecrets*,ArrayCursor*}`; the readiness command is ported in
  T33.3.9); removes the nine `MongoDB*Repository.php` entries and the three backfiller entries from the allow-list of T33.4.7; the plaintext 2FA classification of the deleted backfill is reproduced by the export policy of T33.11.1
  - Files: `src/User/Infrastructure/**`
  - Verify: `make deptrac`, `make psalm`
- **Task:** T33.10.4 `DBCheckSubscriber` on DBAL `SELECT 1`; unit and integration tests
  - Files: `src/Internal/HealthCheck/Infrastructure/EventSubscriber/DBCheckSubscriber.php`
  - Verify: `features/health_check.feature`
- **Task:** T33.10.5 Entrypoint waits on PostgreSQL (`dbal:run-sql 'SELECT 1'`) instead of `doctrine:mongodb:mapping:info`
  - Files: `infrastructure/docker/php/docker-entrypoint.sh`
  - Verify: container starts
- **Task:** T33.10.6 Tests and tooling that name MongoDB: Behat `EnvironmentKernel`, GraphQL memory test case service ids, `tests/Load/run-worker-memory-soak.sh`, `docker-compose.load-tests.yml`, Bats assertion, `DocumentDbTlsRuntimeConfigTest` (replace by a PostgreSQL `sslmode` config test), `ProductionSecretsWiringTest`, `ProductionSecretsConfigurationListenerTest`,
  `tests/Load/reset-load-test-state.sh`, the Behat contexts and the integration tests of T33.1.9, `tests/Integration/Auth/ProductionConfigValidationTest.php` (MongoDB TLS assertion becomes a PostgreSQL `sslmode` assertion), `tests/Integration/Internal/HealthCheck/Infrastructure/EventSubscriber/DBCheckSubscriberTest.php` and `tests/Integration/Support/MongoPersistenceProbe.php`
  (deleted); the `mongodb` compose service of `docker-compose.yml`, `docker-compose.override.yml` and `docker-compose.load-tests.yml` and the `MONGODB_URL` lines of `.env`, `.env.test` and `.env.load_test`; port `ProductionSecretsConfigurationListener` (and its `config/services.yaml` arguments) from the `MONGODB_URL` password to the `DATABASE_URL` password, and drop
  `MONGODB_URL` and the `mongosh` user creation from the `Makefile` passkey targets
  - Files: listed files, `src/Shared/Application/EventListener/ProductionSecretsConfigurationListener.php`, `config/services.yaml`, `Makefile`, `docker-compose*.yml`, `.env*`, `tests/Integration/**`
  - Verify: `make behat`, `make memory-tests`, `make bats`, `make integration-tests`
- **Task:** T33.10.7 Gate: `no-odm-check` over composer, config, src and tests (`DocumentManager`, `Doctrine\ODM`, `MongoDB\`, `mongodb`) with an allow-list of exactly the paths LT-1 to LT-9 of `US-ADR-14` (the S33.11 and S33.12 legacy tooling, matched by exact path)
  - Files: `Makefile`
  - Verify: fails on fixtures
- **Task:** T33.10.8 Docs and diagrams: `docs/*.md` Mongo mentions, `README.md`, `workspace.dsl` database component
  - Files: docs, `workspace.dsl`
  - Verify: `structurizr-architecture-sync` applied
- **Task:** T33.10.9 Optional **[protected]** cleanup: stale `phpinsights.php` exempt entries are harmless and left untouched; any `deptrac.yaml` change is requested only if `make deptrac` demands it
  - Files: none expected
  - Verify: `make ci`
- **Task:** T33.10.10 Full run
  - Files: `make ci`, `make memory-tests`, `make smoke-load-tests`
  - Verify: thresholds at or above today's values
- **Task:** T33.10.11 Report to maintainers (not edited by the story): `.claude/php-sdlc.yml` still says `persistence.mapper: doctrine-odm`, `engine: mongodb` and `capabilities.observability_emf: true`; skills `database-migrations`, `query-performance-analysis`, `observability-instrumentation` describe MySQL, ODM or EMF
  - Files: list in the PR description
  - Verify: maintainer issue opened

AC: Given the repository, When dependencies are listed, Then no MongoDB driver or ODM remains in `require`, the non-dev lock packages, the production and worker image stages or the normal CI and compose paths; the only exceptions are the legacy-tool allow-list LT-1 to LT-9 of `US-ADR-14` (isolated A1-false tooling), deleted by T14.11.4. Given the deleted
`app:encrypt-plaintext-two-factor-secrets` backfill, When a plaintext 2FA secret exists in a legacy store, Then the export policy of T33.11.1 reports and excludes it. Given a MongoDB reference planted outside that allow-list, When the gates run, Then they fail. Given the
mutation test and quality gates, When run, Then thresholds stay at or above current values.

### S33.11 Export tool and dual-read verifier

Org: 5 days · P3 wave 5 · Depends on: S33.4 · Human-only: no · Traces: FR-73 · Repo req: US-FR-28

- **Task:** T33.11.1 Read-only legacy source adapter over a MongoDB-compatible store (BSON to canonical arrays); `mongodb/mongodb` in `require-dev`, `ext-mongodb` stays in `frankenphp_base` until T33.10.1 moves it to the dev/test and `legacy_migration` stages, services registered only in the `legacy` Symfony environment (`US-ADR-14`); **[protected]** request through the label a
  `deptrac.yaml` layer `MongoDB` (`^MongoDB\\.*`) allowed from Infrastructure, removed again by T14.11.4; the reader also owns the shared eligibility and exclusion policy of `US-ADR-14` (`classify`: eligible, or excluded with a reason, in the order of `US-ADR-14`: (a) expired or consumed passkey challenge, (b) plaintext 2FA secret, (c) dependent of an excluded user by logical
  user id, transitively: sessions, reset tokens, pending 2FA, recovery codes, social identities, e-mail change requests, passkey credentials and challenges, unlinks, refresh tokens through their session, (d) `ambiguous OAuth identity` for every user: user-bound OAuth access tokens and codes (a non-null `user_identifier`) and every OAuth refresh token (also one with a null or
  dangling `access_token`; the client-credentials grant issues none); client-credentials access tokens (null `user_identifier`) are imported; the reason is that `user_identifier` is the e-mail and nothing proves whose address it was when the token was issued), called by export and verify
  - Files: `src/User/Infrastructure/Adapter/LegacyStoreReader.php` (existing `Adapter` directory), `composer.json` (`require-dev`), `Dockerfile` (`legacy_migration` stage), `config/services_legacy.yaml` (new), `config/services.yaml` (exclude the three files from the default scan), `deptrac.yaml`
  - Verify: fixture store reads all 15 collections, `make deptrac`
- **Task:** T33.11.2 `app:export-legacy-store`: batches through the ORM mapping, computes `normalized_email`, reports collisions, resumable by collection and last id, `--dry-run`; writes only eligible records under the shared policy of T33.11.1 and an exclusion report
  - Files: `src/User/Infrastructure/Command/ExportLegacyStoreCommand.php`
  - Verify: counts equal on a fixture store (eligible set); exclusion report lists the excluded records
- **Task:** T33.11.3 `app:verify-legacy-store`: counts, per-record canonical hash at millisecond precision and table checksum over the eligible set, plus a separate check of the excluded set against the exclusion report (per-reason counts and ids equal, no excluded id in the target), report file
  - Files: `src/User/Infrastructure/Command/VerifyLegacyStoreCommand.php`
  - Verify: a mutated record is reported; an excluded record found in the target is reported
- **Task:** T33.11.4 Rehearsal compose profile with a MongoDB fixture container (not in the production image; allow-list LT-6)
  - Files: `docker-compose.rehearsal.yml` (new), `Makefile` `rehearsal-up`
  - Verify: fixture import works
- **Task:** T33.11.5 Tests: unit at 100 percent, integration with the fixture store
  - Files: `tests/Unit/User/Infrastructure/Adapter/LegacyStoreReaderTest.php`, `tests/Unit/User/Infrastructure/Command/{Export,Verify}LegacyStoreCommandTest.php`, `tests/Integration/Migration/**` (allow-list LT-7), `phpunit.xml.dist`, `Makefile`
  - Verify: `make unit-tests`; `tests/Integration/Migration` is excluded from the Integration suite in `phpunit.xml.dist` and run by a new make target `legacy-migration-tests` (`rehearsal-up`, `APP_ENV=legacy`), listed in LT-6

AC: Given a fixture store, When exported and imported, Then counts equal and the dual-read finds no
difference. Given a changed record, When verified, Then the verifier reports it. Given expired or consumed passkey challenges and a user with a plaintext 2FA secret, with a session, its refresh token, a recovery code, an access token keyed by the user's e-mail and a refresh token of that user, and with an excluded user's old address reassigned to an eligible user who has an
OAuth access token still keyed by that address, and with a client-credentials access token (null `user_identifier`) and a refresh token whose `access_token` is null, in the fixture store, When exported and verified, Then these records are excluded: the expired or consumed challenges (category (a)); the user with the plaintext 2FA secret (b); that user's session, its refresh
token and its recovery code (c); the access token keyed by that user's e-mail, the access token under the reassigned address and every OAuth refresh token, the one with a null `access_token` included (d, `ambiguous OAuth identity`). None of them is in the target or in the eligible counts, hashes and checksum, and the verifier counts none as eligible; each is present, counted
and verified separately, by category, in the exclusion report. The client-credentials access token (null `user_identifier`) is not excluded: it is imported, counted as eligible and compared by hash. Sequencing note: S33.10
removes the MongoDB driver from the production image, so the tools run from the separate `legacy_migration`
image stage defined in T33.11.1 with `APP_ENV=legacy` and are not part of the runtime image (`US-ADR-14`);
the S33.10 gates are scoped to production and runtime paths and carry the exact-path allow-list LT-1 to LT-9 of `US-ADR-14`, so they pass with the tooling present (independent review IR-U01); T14.11.4 deletes it.

### S33.12 Data-migration rehearsal in test

Org: 3 days · P3 wave 6 · Depends on: S33.11, S30.3 (repo adds S14.7 for the import Job template, IR-U04) · Human-only: yes (freeze and switch decisions) · Traces:
FR-73 · Repo req: US-FR-29 (contributes to US-FR-15) · Conditional on A1-false

| Task                                                                                                                                       | Files                                            | Verify                                   |
| ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------ | ---------------------------------------- |
| T33.12.1 Runbook for the rehearsal (restore snapshot copy, export, import, verify, record)                                                 | `docs/data-migration-runbook.md` (new)           | reviewed by a maintainer                 |
| T33.12.2 Import Job template gated by `import.enabled=false` default                                                                       | `deploy/chart/templates/job-import.yaml`, values | helm-unittest: absent by default         |
| T33.12.3 Rehearsal execution and report (counts, indexes, checksums, freeze time, and the excluded OAuth rows counted by reason and table) | report attached to #572                          | sign-off by the product owner            |
| T33.12.4 Failure path: on mismatch the rehearsal fails and the old store stays authoritative                                               | runbook section                                  | exercised once with a planted difference |

AC: Given the copy, When the rehearsal runs, Then counts, indexes and checksums match over the eligible set, the exclusion report is recorded, and the freeze
duration is recorded. Given user-bound OAuth access tokens and codes and every OAuth refresh token in the copy, When the rehearsal report is written, Then it lists their count per table as excluded category (d), `ambiguous OAuth identity` and none is in the target. Given a mismatch, When verified, Then the rehearsal fails and the old store stays
authoritative.

## Section 3. E14 Run user-service on Kubernetes (#573)

Epic goal and org counts: 18 stories, 51 planned engineer-days, phase P3, depends on E2, E8, E9, E13, E16,
E28, E33, E36. S14.1 to S14.13 are the original 13 stories (39 days). S14.14 to S14.18 (12 days) are the org
parity stories of decisions P-D4 to P-D6 and are mirrored below with repository tasks. Repository decisions:
`US-ADR-9` to `US-ADR-13` and `US-ADR-16` to `US-ADR-19`.

### Test-gate map for this repository (US-FR-35 to US-FR-37, US-NFR-15)

The CD test gate has three layers plus the lanes that already exist. A layer never replaces a lane.

- **Layer:** L1 Publish precondition
  - Where it runs: the org `service-publish.yml` on the exact merged SHA, input `quality_target: ci-release`, no cloud or registry credentials
  - What runs: `make ci-release` (new): `make start`, then the whole of `make ci` (`phpcsfixer`, `phpinsights`, `composer-validate`, `check-requirements`, `check-security`, `validate-configuration`, `check-workflow-secret-isolation`, `check-jwt-key-permissions`, `psalm`, `psalm-security`, `deptrac`, `setup-test-db`, both passkey readiness checks, `unit-tests` at 100 percent,
    `integration-tests`, the full `behat` suite, OpenAPI generate, diff and validate, `schemathesis-validate`, `infection` at MSI 100), then `git diff --exit-code`
  - Binding effect: no image is built, signed, pushed or attested and no release pull request opens; `deploy/ci` is red
  - Story: S14.7 T14.7.9
- **Layer:** L2 TEST verify
  - Where it runs: Argo Rollouts pre-promotion analysis in TEST, three Jobs against the deployed release
  - What runs: the `deployed-smoke` Behat suite (`make smoke-deployed`), Schemathesis on the live contract (`make schemathesis-deployed`), the k6 smoke with budgets (`make smoke-load-tests-deployed`)
  - Binding effect: a red, late or undeclared Job aborts the Rollout, `deploy/verify` is failure and `deploy/prod` does not advance; a service without the Job fails
  - Story: S14.14 T14.14.1 to T14.14.6, T14.14.10
- **Layer:** L2 org end-to-end
  - Where it runs: S36.3 suite after each promotion in TEST
  - What runs: registration, token, a call through the gateway and a notification event
  - Binding effect: `deploy/test-e2e` blocks `deploy/prod`
  - Story: org S36.3 (flows from T14.14.1)
- **Layer:** L3 Prod
  - Where it runs: after every prod sync and during the canary
  - What runs: read-only post-sync smoke (`make smoke-deployed-readonly`, GET only) as a canary analysis step, with the one-per-minute probes of S9.8 and the low-traffic rule of S36.6
  - Binding effect: a failure aborts the canary and rolls back; the result is a commit status
  - Story: S14.14 T14.14.7
- **Layer:** Nightly
  - Where it runs: schedule
  - What runs: `load-tests.yml` keeps its cron `17 2 * * *` and `make load-tests` on compose; `nightly-deployed.yml` (new) runs the full `deployed-smoke`, `schemathesis-deployed` and the k6 average profile against TEST
  - Binding effect: a red run opens or updates one issue
  - Story: S14.14 T14.14.8
- **Layer:** PR lanes, unchanged
  - Where it runs: every pull request
  - What runs: `tests.yml`, `E2Etests.yml` (`make behat`), `infection.yml`, `psalm.yml`, `phpinsights.yml`, `deptrac.yml`, `schemathesis.yml`, `openapi-diff.yml`, `graphql-diff.yml`, `memory-tests.yml`, `cache-performance-tests.yml`, `load-tests.yml` (`make smoke-load-tests`), Bats
  - Binding effect: the checks of `.github/required-pr-checks.txt`
  - Story: S14.9 T14.9.1; `check-gate-lanes` T14.14.9

Subset rule: the deployed smoke is a subset. The existing Behat contexts drive the Symfony kernel in process
and prepare data in the database (F18), so the full suite cannot run against pods. The full Behat suite stays
binding twice, on every pull request (`E2Etests.yml`) and on the merged SHA before publish (L1). Schemathesis
against the deployed service runs safe operations and negative inputs; the stateful run stays in
`make schemathesis-validate`, which is part of `make ci`. The k6 smoke keeps the `smoke` thresholds of
`tests/Load/config.json.dist`; the average, stress and spike profiles stay in the nightly compose lane.
`check-gate-lanes` (T14.14.9) fails when a lane above disappears or is loosened.

### S14.1 Production-ready image

Org: 3 days · P3 wave 2 · Depends on: S13.1 · Human-only: no · Traces: FR-58 · Repo req: US-FR-1, US-FR-2, US-FR-3, US-FR-4

- **Task:** T14.1.1 Split `Dockerfile` into `runtime_base` (runtime libraries only; no git, composer, curl build deps, make, bash), `vendor_build` (composer install `--no-dev`, autoload dump, cache warmup), `frankenphp_prod` (non-root uid 10001, `COPY --chown`, no `.env*`, `APP_RUNTIME_OPTIONS={"disable_dotenv":true}` instead of `composer dump-env prod`), keep `frankenphp_dev`;
  digests for base images
  - Files: `Dockerfile`, `.dockerignore` (`.env`, `.env.*`, `config/jwt/*.pem`), `docker-compose.load-tests.yml` (the load-test `php` service builds a dev-derived load-test stage, or receives the env and keys it needs, so `make smoke-load-tests` stays green), `docker-compose.schemathesis.yml` (the Schemathesis `php` service builds the same dev-derived test stage, or receives
    the env it needs, so `make schemathesis-validate` stays green)
  - Verify: image test, `make smoke-load-tests`, `make schemathesis-validate`
- **Task:** T14.1.2 Read-only root: Caddy listens on 8080 (app) and 9090 (management), `admin off`, writable paths only on emptyDir (`/tmp`, `/data`, `/config`, `var/cache` pre-warmed)
  - Files: `infrastructure/docker/caddy/Caddyfile.prod`, `worker.Caddyfile`, `infrastructure/docker/php/conf.d/app.prod.ini`
  - Verify: container runs with `--read-only`
- **Task:** T14.1.3 `GET /healthz` liveness (no downstream call) and route
  - Files: `src/Internal/HealthCheck/Application/Controller/LivenessController.php` (new), `config/routes.yaml`
  - Verify: `features/health_check.feature`, unit test
- **Task:** T14.1.4 Readiness requires the key material: JWT, OAuth, 2FA keys present and readable; missing key fails `/api/health` and not `/healthz`
  - Files: `src/Internal/HealthCheck/Infrastructure/EventSubscriber/KeyMaterialCheckSubscriber.php` (new)
  - Verify: Behat: key file removed gives not ready and live
- **Task:** T14.1.5 Keys from a Secret only: remove `lexik:jwt:generate-keypair` from the entrypoint and `post-install-cmd` for non-dev; reject the committed dev `APP_SECRET` in prod; permission check for mounted files (0440)
  - Files: `infrastructure/docker/php/docker-entrypoint.sh`, `composer.json`, `Makefile` `check-jwt-key-permissions`, `tests/Integration/Auth/ProductionConfigValidationTest.php`, `JwtKeyPermissionsTest.php`
  - Verify: tests green
- **Task:** T14.1.6 Timeout inventory and settings (#533): DBAL `connect_timeout`, role `statement_timeout`, Valkey `timeout`/`read_timeout` in DSN, SMTP `timeout`, Kafka socket timeout, OAuth provider timeouts (existing), Caddy `read_body`/`write` timeouts, PHP `max_execution_time`
  - Files: `config/packages/*.yaml`, `.env`, `docs/performance-frankenphp.md`
  - Verify: `tests/Unit/Config/TimeoutConfigTest.php`
- **Task:** T14.1.7 Image test target and Trivy gate: uid not 0, root read-only, absent binaries (`composer`, `git`, `make`, `bash`, `curl` build deps), no `.env*`, no `*.pem`
  - Files: `tests/CLI/bats/image_tests.bats` (new), `Makefile` `image-test`, `image-scan` (new, Trivy pinned by digest)
  - Verify: bats and Trivy green
- **Task:** T14.1.8 Remove `HEALTHCHECK curl localhost:2019` (probes replace it)
  - Files: `Dockerfile`
  - Verify: n/a

AC: Given the image, When scanned and run, Then it is non-root with a read-only root and Trivy shows no
critical finding. Given a missing key Secret, When the pod starts, Then readiness fails and liveness stays up.
Repo additions: the container listens on 8080 (chart `service.port`), and `make openapi-diff` and the GraphQL
inspector stay unchanged because `/healthz` is a plain Symfony route, not an API Platform resource.

### S14.2 Idempotent consumers (#531)

Org: 3 days · P3 wave 4 · Depends on: S13.3 (repo adds S33.3 for the idempotency table, see readiness RF-1, and S14.7 for the chart parts of T14.2.3, the `worker-outbox` Deployment; S14.7 sits in wave 3, before S14.2 in wave 4, so no wave moves) · Human-only: no · Traces: FR-58 · Repo req: US-FR-5

- **Task:** T14.2.1 Handler inventory with strategy and decision per subscriber (table in `docs/design-and-architecture.md`): `SendEmailMessage` handler (message id; retired by T14.2.3, which sends all mail through `mail_deliveries`), `UserRegisteredBatchMessageHandler` (id and unique e-mail; duplicate of the same user id is success), `DomainEventMessageHandler` subscribers
  (retryable and idempotent versus best effort), including the
  subscribers added since the first inventory (account notification, social link and unlink notifications, e-mail change)
  - Files: docs
  - Verify: reviewed
- **Task:** T14.2.2 Declare strategy through the E13 contract (`IdempotentHandlerInterface` or attribute) on every handler and subscriber
  - Files: `src/**/MessageHandler/*`, `src/**/EventSubscriber/*`, `src/Shared/Infrastructure/Bus/Event/Async/DomainEventMessageHandler.php`, `migrations/Version<timestamp>ProcessedMessages.php` (new, shape from the E13 package)
  - Verify: unit tests
- **Task:** T14.2.3 Durable mail-delivery record for non-transactional effects (e-mail): table `mail_deliveries` unique on `(event_id, event_type, subscriber, message_role)`, with `message_role` a stable per-message key (never an e-mail address; `confirm_new_address` and `notice_old_address` for `EmailChangeRequestedEventSubscriber`, `default` otherwise); the token state and
  the `pending` intent rows (with the encrypted `payload`: recipient, subject, body with its link, template name and template context, everything `EmailFactory::create()` needs) are written in the one transaction of the writer (`RequestPasswordResetCommandHandler` for the reset token, `SendConfirmationEmailCommandHandler` for the confirmation token,
  `EmailChangeRequestedEventSubscriber` for the e-mail change; a request-time writer, that is the reset request and the resend paths `ResendEmailProcessor` and `ResendEmailMutationResolver`, uses a transaction of its own and skips the fast path, leaving the send to the relay, so no SMTP latency enters the uniform 204 response; the remaining database-write difference between a
  known and an unknown reset account is closed by a response floor, `PASSWORD_RESET_MIN_RESPONSE_MS`, set above the known-account p99 and applied to both branches, the tail above that p99 is the stated residual, and the gateway rate limit is the outer bound); the reset token and the e-mail change request
  are PostgreSQL tables written in the same transaction as the intent, while the confirmation token lives in Valkey, so its writer writes its digest first and then commits the intent with its `token_hash` (a failed digest write writes nothing, a failed commit of a first send leaves an orphan token that expires and no mail, and a token that later vanishes is caught by the currency check and ends
  `skipped`; a confirmation writer, the registration included, writes the new digest key before the transaction through `RedisTokenRepository::saveDigest()` (the writer checks that the write returned success and aborts the intent transaction otherwise, because `save()` ignored the per-key results) and writes the owner key only after the commit through `saveOwner()` (best effort and conditional: it
  writes only while the committed head, read by primary key, still names this token; a failed, stale or late write changes nothing for validity, because the head is authoritative once it exists, and a failed write increments `user_service_confirmation_owner_write_failures_total`; a delayed owner write that lands after the user's delete recreates an inert owner key, because the
  relay, the fast path and `ConfirmUserCommandHandler` (through `GetUserQueryHandler`) all need the user, which no longer exists), so a failed commit never touches the owner key and a mailed link stays valid until a newer intent
  commits (residual: save A, save B, commit and mail B, then commit A makes A the head and B's link is rejected), and it does not delete
  the previous digest key (retain until replaced; the registration and resend paths stop calling `deleteSupersededTokenValue` before the commit, and the
  Redis repository does not read PostgreSQL), a confirmation link is valid when its token, found by digest, is unused and unexpired
  and is the token whose `token_hash` is on the head intent (the latest committed confirmation intent) of the user, or, for a user with no head row, the owner-current token (`findByUserId`), decided by the application-level `ConfirmationTokenCurrencyValidator`;
  the latest committed intent of a user is the head row of the new table `confirmation_intent_heads` (`user_id varchar(255) PRIMARY KEY`, `latest_intent_id bigint NOT NULL`, `token_hash` NOT NULL; advisory locks are forbidden behind the Pooler), which the writer, in the intent transaction, first reads with `SELECT ... FROM confirmation_intent_heads WHERE user_id = :u FOR
  UPDATE` (absent on a first registration), then inserts the intent (the identity `id` is database assigned and omitted from the insert) and then upserts with `INSERT ... ON CONFLICT (user_id) DO UPDATE`;
  every intent writer first reads the user row `FOR KEY SHARE` in its transaction (it conflicts only with `DELETE` and key updates, so ordinary user updates are not blocked) and skips a user that no longer exists, token-free notice writers (the subscriber of `PasswordChangedEvent` and the like) and the redrive path included (the primary mechanism against an orphan head row;
  the cleanup command also deletes head rows whose user is gone, as a safety net; exception: `EmailChangeRequestedEventSubscriber` takes the user row `FOR NO KEY UPDATE` instead; it still makes a delete wait and still skips a user that no longer exists (the locking read returns no row once the delete has committed), it briefly blocks plain updates of that one user for its short writer
  transaction, and the lock order stays user row first), the writer locks the user row, then the head, and only then inserts a delivery row, and the relay only reads the head, by primary
  key, without a lock, `latest_intent_id` has no foreign key to `mail_deliveries` (the purge deletes delivery rows and the validator uses the head's `token_hash`), and when no head row exists a registration and an immediate resend both insert and the later commit wins the
  head through the primary key, so the earlier link is rejected once the head names the later token (tokens mailed before S14.2 have no head row and are valid as owner-current until the first committed intent creates it; a failed resend commit leaves their owner key untouched); the superseded key is the `token_hash` of the old head, and after the commit the writer
  deletes that digest key,
  best effort and never the digest of the new head (a leftover key is rejected by the rule and expires with its TTL), so a failed commit, two concurrent failed commits or a Valkey error never invalidate the link on the latest committed intent, which always stays valid (commits out of save order excepted: the stated residual in which the later commit supersedes an earlier
  mailed link), no restore step exists and confirming a link costs one primary-key read of the head);
  before step 2 the fast path and the relay run a per-role currency check against the store named by `subscriber` and `message_role` (the Valkey confirmation store, `password_reset_tokens`, `email_change_requests` by the confirmation or the cancellation hash), and for the confirmation token the digest found by `findByHash` must be the token on the user's head intent or, for a
  user with no head row, the owner's current token (`findByUserId`), as `find()` checks through the same validator, so a digest left by two concurrent resends is superseded; a token that is gone, superseded, used or expired (the Valkey TTL, `isExpired()` on `PasswordResetToken` and
  `EmailChangeRequest`) makes the row `skipped` with `payload` and `sent_at` NULL (so does a user that no longer exists, read by primary key for every row, token-free notices included; a row already `claimed` and mid-send still goes out, the stated residual) and the log line `Skipped a confirmation e-mail whose token is no longer current` (with the kind for the other roles);
  the step-0 lookup is a no-op for a
  command-handler writer (its event id is minted on each attempt, so recovery relies on the transaction and the relay) and reuses committed intents for a subscriber writer, never regenerating tokens; `PasswordResetRequestedEvent`, `PasswordResetEmailSentEvent` and `ConfirmationEmailSentEvent` drop the token (they carry the user id and the token id; `UserConfirmedEvent.tokenValue`
  is a SHA-256 digest and `EmailChangeRequestedEvent` has no token), `RequestPasswordResetCommandHandler` records `PasswordResetEmailSentEvent` through the `PasswordResetEmail` aggregate with the token-free payload, in the transaction of the token save and the intent, and its id is the intent's `event_id`; `SendPasswordResetEmailCommandHandler`, `SendPasswordResetEmailCommand`,
  its factory and interface, `PasswordResetRequestedEventSubscriber` and `PasswordResetEmailSentEventSubscriber` are removed (its log line moves to the relay mark), `ConfirmationEmailSentEventSubscriber` loses the mail send (its currency check, extended to every token kind with the store's own expiry, and its log line move to the relay and the fast path) and the consumers are
  updated, so no event, outbox row, topic message or
  dead-letter entry holds a raw token, and token-bearing mail is sent over SMTP directly through the Symfony Mailer `TransportInterface` (or a mailer built without a message bus, because `MailerInterface::send()` with Messenger routing would dispatch `SendEmailMessage` onto `user.mail.v1`) and never through `send-email` or `user.mail.v1`; after the commit, claim by a conditional
  `UPDATE` from `pending`, stale-lease
  takeover by a conditional `UPDATE`, mark sent (clearing
  `payload`) or release back to `pending` with a lease-token check (fencing);
  every predicate carries `event_id`, `event_type`, `subscriber` and `message_role`; deterministic `Message-ID` `sha256(eventId . eventType . subscriber . messageRole)` on every attempt (`US-ADR-9`). `payload` is stored encrypted through a separate `MailPayloadEncryptor` (the AES-256-GCM scheme of the 2FA secret, own key `MAIL_PAYLOAD_ENCRYPTION_KEY` from the mounted Secret,
  key-id prefix, optional `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS` with explicit id variables, kept until no row carries the old id; the 2FA key and ciphertext format are unchanged; a start-up and readiness check fails when a payload carries an id with no configured key; the table is new, so an unprefixed payload cannot occur), is never logged
  and is set to NULL at the mark; the table has `status` in `pending`, `claimed`, `sent`, `skipped` or `failed`, a nullable `token_hash` (the SHA-256 digest of the token the mail carries, set for every token mail and NULL for a security notice; the relay reads the store from `subscriber` and `message_role`), an identity column `id` (`bigint GENERATED ALWAYS AS IDENTITY`,
  unique, database assigned and omitted from inserts), a `user_id varchar(255) NOT NULL` (the owner of the mail, written for every kind, with a plain btree index as the per-user key for the erasure by `UserDeletedMailRecordsSubscriber` and the key a later export would use), a nullable `acknowledged_at` (set by `app:acknowledge-mail-failures`), `attempts`, `next_attempt_at`, a
  nullable `failed_reason` and a
  nullable `failed_at` (set together when the row
  ends `failed`) and an immutable `created_at` (new rows start at the
  commit time for both; a release sets `status = 'pending'`, `attempts = attempts + 1` and `next_attempt_at = now() + backoff(attempts + 1)` on the old row, with `backoff(n) = min(base * 2^(n-1), cap)` as defined in `US-ADR-9`), a row of any kind ends `failed` (`payload` and `sent_at` NULL, `failed_at` set, a log line without the address or token, and
  `user_service_mail_deliveries_failed_total{subscriber,message_role,reason}` incremented) on a recipient-specific permanent rejection (a 550, 551 or 553 reply at the `RCPT TO` stage with enhanced status `5.1.x`, or `5.2.1` or `5.2.2` by policy, or a per-message permanent rejection: a 5xx reply to `DATA` or to the end-of-data dot with enhanced status `5.2.3`, `5.3.4` or
  `5.6.x`, `reason` `message_rejected`, not counted by the breaker, while any other 5xx at DATA stays relay-wide with `user_service_mail_relay_errors_total` `class` `config` (accepted residual: a deterministic per-message 5xx outside the list, for example `554 5.7.1`, retries until a person intervenes, visible through that counter); the stage tagged by a subclass
  `StageTaggingEsmtpTransport extends EsmtpTransport` that overrides the public `executeCommand(string
$command, array $codes)`, derives the stage from the command verb (AUTH, MAIL FROM, RCPT TO, DATA, or the end-of-data dot), and rethrows the `TransportException` tagged with that stage and the enhanced status parsed from the server reply; it is built by a custom transport factory registered for the `smtp` scheme, so authenticators that call `$client->executeCommand()` are
  tagged as AUTH too; `reason` `permanent_rejection`) or when a release would make `attempts` reach `MAIL_DELIVERY_MAX_ATTEMPTS` (default 20, `reason` `max_attempts`, over the waits `backoff(1)` to `backoff(19)`, at most 19 times `cap`) or when a lease takeover would (`reason`
  `lease_expired`: the takeover is a conditional `UPDATE` that also sets `attempts = attempts + 1`, counts as an attempt without a backoff and so ends a send that keeps crashing or hanging past the lease), the failed `UPDATE` also sets `attempts = attempts + 1` so a `max_attempts` row stores the maximum, the `lease_expired` one also sets `lease_token = NULL` and matches only
  `attempts + 1 >= :max` (the exact complement of the takeover, so the relay runs both with no read in between), the mark, release,
  skip and failed updates all add `AND status = 'claimed'` to the lease-token check so that a stale holder's late mark or release updates zero rows and records the fencing metric, the failed log line and counter fire only when exactly one row changes, while a temporary 4xx keeps retrying; a relay-wide failure (535, 530 or 534, another 5xx not tied to one recipient, a `5.7.x` at
  `RCPT TO`, a TLS, connection or configuration error, an undecryptable payload, or the circuit breaker, which treats a recipient rejection as relay-wide when `MAIL_RELAY_RCPT_REJECTION_BREAKER` (default 5) `permanent_rejection` failures, counted from `failed_reason` and `failed_at` over the last `MAIL_RELAY_RCPT_REJECTION_WINDOW_SECONDS` (default 600) across passes and the
  current pass, (which already includes the rows this pass ended) would be reached, and stops the pass; once tripped it stays open until a later `RCPT TO` is accepted, every recipient rejection is released as relay-wide (`rcpt_breaker`) while it is open, with `attempts + 1` so that a row ends `failed` with `rcpt_breaker_exhausted` at the cap when no `RCPT TO` is ever accepted, at most
  `MAIL_RELAY_RCPT_REJECTION_BREAKER − 1` rows fail with `permanent_rejection` per window while `RCPT TO` acceptances continue elsewhere, the
  decision serialised across pods because the relay classifies a recipient rejection in one transaction that first takes `SELECT ... FROM mail_relay_state WHERE id = 1 FOR UPDATE`, then counts, then commits the `failed` `UPDATE` or trips the breaker (no transaction locks a delivery row before `mail_relay_state`, the classification transaction runs at READ COMMITTED, no SMTP
  I/O happens while the lock is held and the release to `rcpt_breaker` after a trip runs in the same transaction; a
  partial relay-wide cause such as one provider blocklisting one domain is an accepted residual, mitigated by the failed-delivery alert and a per-domain dashboard panel), and the state lives in the single-row table `mail_relay_state` (`id = 1` with `CHECK (id = 1)`, inserted by the migration; `rcpt_breaker_opened_at`, `last_rcpt_accepted_at`, written with database event times
  as `GREATEST(column, clock_timestamp())`; open while `rcpt_breaker_opened_at IS NOT NULL AND rcpt_breaker_opened_at > COALESCE(last_rcpt_accepted_at, '-infinity')`), so it survives across passes and pods; on the fast path a recipient-specific rejection at `RCPT TO` never ends the row: the handler releases it to `pending` without `attempts + 1` and with `next_attempt_at =
now()`, and the relay classifies it inside a pass under the breaker) never ends a row `failed` or clears its payload (the class `rcpt_breaker` is the exception: at the attempt cap it ends `failed` with `rcpt_breaker_exhausted`, keeps the payload and pages): it releases the row to `pending` with `next_attempt_at = now() + cap` and no `attempts + 1` (except the class `rcpt_breaker`, which adds
  `attempts + 1`), increments `user_service_mail_relay_errors_total{class}` and recovers once the credentials are fixed, and a
  mail relay loop, the console command `app:relay-mail-deliveries` with its `--once` option, created here in S14.2 and run in the compose workers, in the legacy supervisord worker image and in the `mail-relay` container of the `worker-outbox` Deployment that T14.2.3 creates, which the outbox relay of S14.3 shares (T14.3.3), polls due `pending` rows and `claimed` rows with an
  expired lease and runs claim, send and mark, with a
  lease longer than the worst-case send time and a capped doubling backoff, so delivery does not depend on a redelivery that `processed_messages` would skip, and the handler's own send after the commit is the fast
  path; a bounded purge, a third cleanup command `app:cleanup-stale-mail-deliveries` (T14.3.3 adds its entry to the cleanup CronJob), deletes `pending`, `claimed` and `skipped` rows with a `token_hash` selected by `created_at` older than the longest token lifetime, a backstop for the currency check (the relay could not send a `pending` or `claimed` row in time, a `skipped` row is
  a terminal outcome and is not counted; a token-free notice is never skipped (except when the user no longer exists) or purged while unsent and retries with backoff under the `oldest_due_age` alert until it is sent or ends `failed`; the purge also clears, by setting NULL, the `payload` of an unacknowledged `rcpt_breaker_exhausted` row with a `token_hash` once `created_at` is
  older than the longest token lifetime, keeping the row for the gauge and the alert), and `sent` rows selected by `sent_at` and `failed` rows with `acknowledged_at` set, selected by `failed_at`, older than the fixed 30-day retention window (never below
  the 14-day dead-letter retention of `US-ADR-19`; neither the purge nor the erasure deletes a `failed` row with `acknowledged_at IS NULL`), increments `user_service_mail_deliveries_purged_total` for each `pending` or `claimed` row and is covered by the alert of T14.15.1,
  which also fires on `user_service_mail_delivery_oldest_due_age_seconds`, while the durable gauge `user_service_mail_deliveries_failed_unacknowledged{reason}` is above 0 (non-paging, `severity: ticket`, for `permanent_rejection` and `message_rejected`, paging for `max_attempts`, `lease_expired` and `rcpt_breaker_exhausted`; the count of `failed` rows with `acknowledged_at IS
  NULL` per `failed_reason`,
  exported on each relay pass, so a relay that crashes after the `failed` commit and before the counter increment, or is down longer than any window, is still
  alerted until an operator runs `app:acknowledge-mail-failures`, documented in the runbook), and on any increase of
  `user_service_mail_relay_errors_total`, while `user_service_mail_deliveries_failed_total` is not alerted (no
  new task). The claim, the takeover, the mark and the release each run and commit in their own short
  transaction on a separate connection, after the handler transaction and never
  inside the `doctrine_transaction` of the message
  - Files: `RequestPasswordResetCommandHandler`, `SendConfirmationEmailCommandHandler`, `EmailChangeRequestedEventSubscriber`, `PasswordResetRequestedEvent`, `PasswordResetEmailSentEvent` and `ConfirmationEmailSentEvent` and their subscribers (the removed and updated classes are listed in the tests below),
    `tests/Unit/User/Application/CommandHandler/{SendPasswordResetEmailCommandHandlerTest (removed),RequestPasswordResetCommandHandlerTest (updated: token save, intent and event in one transaction)}.php`, `tests/Unit/User/Application/EventSubscriber/{PasswordResetRequestedEventSubscriberTest,PasswordResetEmailSentEventSubscriberTest}.php` (removed),
    `tests/Unit/User/Application/Command/SendPasswordResetEmailCommandTest.php` and `tests/Unit/User/Application/Factory/SendPasswordResetEmailCommandFactoryTest.php` (removed), `tests/Unit/User/Domain/Event/{PasswordResetRequestedEventTest,PasswordResetEmailSentEventTest}.php` (updated: no token), and the Behat token source `tests/Behat/Support/PasswordResetTokenRecorder.php`,
    replaced by a mail-sink reader that polls the MailCatcher service of the compose files (`mailer`, `MAILER_DSN=smtp://mailer:1025`) and parses the token from the reset link, wired in `config/services_test.yaml` in place of the recorder (`UserPasswordResetRequestContext` keeps its steps, so `password_reset.feature` stays pinned and green); the Behat reset step first runs the mail
    relay once inside the test kernel through the relay console command with `--once`, because the Behat kernel runs in-process against the test database and the compose workers use the dev database and never see test rows, and then polls the sink for a bounded time; MailCatcher is the compose `mailer` service (`docker-compose.override.yml`, `MAILER_DSN=smtp://mailer:1025`) and
    runs in the E2E CI path (`make start`, then `make behat`), `UserRegisteredEventSubscriber` and
    peers, `migrations/Version<timestamp>MailDeliveries.php` (new, with the nullable `failed_reason` column and a CHECK on the five reasons `permanent_rejection`, `message_rejected`, `max_attempts`, `lease_expired` and `rcpt_breaker_exhausted`, the identity `id` column, `user_id varchar(255) NOT NULL` with its btree index and the nullable `acknowledged_at`, the table
    `confirmation_intent_heads`, the single-row
    `mail_relay_state` table of the circuit breaker (`id =
1` with `CHECK (id = 1)`, the row
    inserted by the migration with both timestamps NULL), and a partial index on
    `created_at` where `status` is `pending`, `claimed` or `skipped` and `token_hash` is not null, a partial index on `sent_at` where `status` is `sent` and a partial index on `failed_at` where `status` is `failed` (all three for the purge and the retention) and a partial index on `failed_at` where `status = 'failed' AND acknowledged_at IS NULL` for the unacknowledged count, a
    partial index on `created_at` where `status = 'failed' AND failed_reason = 'rcpt_breaker_exhausted' AND acknowledged_at IS NULL AND payload IS NOT NULL AND token_hash IS NOT NULL` for the payload clear of the purge,
    and the table `confirmation_intent_heads`),
    `src/Shared/Infrastructure/Adapter/MailDeliveryRecord.php` (new, existing `Adapter` directory), `src/User/Infrastructure/Command/RelayMailDeliveriesCommand.php` (new, `app:relay-mail-deliveries` with `--once`), `src/User/Infrastructure/Command/AcknowledgeMailFailuresCommand.php` (new, `app:acknowledge-mail-failures`: `--event-id` acknowledges every unacknowledged `failed`
    row of that event, all message roles; `--message-role` is valid only with `--event-id` and narrows the match to the rows of that event and role, one per subscriber; `--requeue`, valid only with `--event-id`, resets `rcpt_breaker_exhausted` rows to `pending` with `attempts = 0` (it refuses a row whose payload is already NULL), while a plain acknowledgement clears the payload),
    `src/User/Infrastructure/Repository/RedisTokenRepository.php` (`saveDigest()` with its result checked before the transaction, `saveOwner()` after the commit, no superseded delete in either, plus the post-commit delete of the superseded digest key; it does not read PostgreSQL), `src/User/Application/Validator/ConfirmationTokenCurrencyValidator.php` (new, in the existing
    `Validator` directory: the head intent, or owner-current only for a user with no head row, used by the confirmation lookup and
    the relay; it depends on the port), `src/User/Domain/Repository/ConfirmationIntentHeadRepositoryInterface.php` (new: `findLatestConfirmationTokenHash(string $userId): ?string`, `deleteByUserId(string $userId): void`, `deleteOrphaned(): int` for the cleanup safety net, plus the locking read and the upsert of the writer) and
    `src/User/Infrastructure/Repository/DbalConfirmationIntentHeadRepository.php` (new, the DBAL implementation), `src/User/Domain/Repository/MailDeliveryRepositoryInterface.php` (new: `deleteByUserIdExceptUnacknowledgedFailures(string $userId): void` and `clearPayloadsOfUnacknowledgedRcptBreakerExhaustedByUserId(string $userId): void`) with
    `src/User/Infrastructure/Repository/DbalMailDeliveryRepository.php` (new),
    `src/User/Application/EventSubscriber/UserDeletedMailRecordsSubscriber.php` (new, next to `UserDeletedCacheInvalidationSubscriber`: on the `UserDeletedEvent` that `DeleteUserCommandHandler` already records it depends only on the two ports, deletes the user's `confirmation_intent_heads` row and every `mail_deliveries` row of the user except an unacknowledged `failed` row,
    which it keeps and, for an `rcpt_breaker_exhausted` row, clears of its payload (it then holds only the user id and metadata) until it is acknowledged and purged, idempotent and retryable, declared in the T14.2.1 inventory),
    `src/Shared/Infrastructure/Adapter/{MailPayloadEncryptor,StageTaggingEsmtpTransport,StageTaggingEsmtpTransportFactory}.php` (new, the factory registered for the
    `smtp` scheme), `docker-compose.yml` and `docker-compose.override.yml` (a `mail-relay` worker service running the command for the compose files), `infrastructure/supervisor/supervisord.conf` and `infrastructure/supervisor/worker-healthcheck` (each gains the `mail-relay` program, `numprocs = 1`; several processes would also be safe because of the leases) (the program next to
    the `messenger:consume` programs, the runner of the legacy worker image: `.github/workflows/publish-poc-images.yml` only builds and publishes the production web and worker image targets and the repository holds no other deploy job, and the worker target starts its processes from that file) and `deploy/chart/templates/worker-outbox.yaml` (new: the `worker-outbox` Deployment
    with its `mail-relay` container, with fixed replicas, a `terminationGracePeriodSeconds` longer than one relay pass plus the lease, a `preStop` hook, resource requests and limits, and a downstream-free liveness through an exec probe on a heartbeat file that the relay loop touches on each pass, covered by the `worker heartbeat stale` alert of T14.15.1 because each relay pass
    also refreshes `user_service_worker_heartbeat_age_seconds` (T14.4.10), with a helm-unittest
    in `deploy/chart/tests/worker-outbox_test.yaml`; it must exist before the S14.2 gate so that no deployed environment lacks a runner; S14.3 runs the outbox relay in the same Deployment, and T14.8.1 creates `workers.yaml` for the other two workers, so neither story depends on the other's merge order), `.env` and `.env.test` (`MAIL_DELIVERY_MAX_ATTEMPTS`, `MAIL_DELIVERY_BACKOFF_BASE_SECONDS`,
    `MAIL_DELIVERY_BACKOFF_CAP_SECONDS`, `PASSWORD_RESET_MIN_RESPONSE_MS`: non-secret, with `cap` well below the shortest token lifetime; `MAIL_PAYLOAD_ENCRYPTION_KEY_ID` and `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS_ID`, `MAIL_RELAY_RCPT_REJECTION_BREAKER`, `MAIL_RELAY_RCPT_REJECTION_WINDOW_SECONDS`; the keys
    `MAIL_PAYLOAD_ENCRYPTION_KEY` and the optional `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS` come from the mounted Secret and are Secret references in the chart; `PASSWORD_RESET_MIN_RESPONSE_MS` is in the chart `env` too), `deploy/chart/values.yaml` (`env`, rendered into the ConfigMap of T14.7.2)
  - Verify: `password_reset.feature` stays green with the relay run once through `--once` and the token read from the mail sink (the deployed smoke suite only requests a reset (204) and needs no token, and the deployed test and prod mail goes to SES, so no sink is used there); the relay command `app:relay-mail-deliveries --once` makes one pass over the due mail rows and exits;
    the helm-unittest of `worker-outbox.yaml` asserts the fixed replicas, a grace period above one pass plus the lease, the `preStop` hook, the resources and the heartbeat exec liveness probe; a password reset and a confirmation each produce exactly one mail end to end, and no outbox row, topic
    message, DLQ entry or log line contains
    the raw token; the reset response time does not differ between existing and unknown users: request-time writers do not send inline, both branches answer after `PASSWORD_RESET_MIN_RESPONSE_MS`, and a timing test with N = 200 requests per branch asserts that every response is at least the floor, `|median difference| < 5 ms` and a two-sample KS test with p > 0.01, in a
    non-blocking nightly job; a resend between the intent and the send makes the old confirmation intent `skipped` (`payload` and `sent_at` NULL) and only the new mail goes out; a reset token or an e-mail change request that is replaced, used or expired before
    the send ends `skipped` and sends nothing; a token-free notice is neither skipped nor purged while unsent and ends `failed` only on a recipient-specific permanent rejection (550, 551, 553 at `RCPT TO` with `5.1.x`, or `5.2.1`/`5.2.2` by policy), a per-message rejection (`5.2.3`, `5.3.4` or `5.6.x` at DATA) or after `MAIL_DELIVERY_MAX_ATTEMPTS` attempts, with `payload` and
    `sent_at` NULL, a log line without the address or token and
    `user_service_mail_deliveries_failed_total` incremented with the right `reason`, while a
    temporary 4xx keeps retrying; repeated lease expiry (a send that crashes or hangs past the lease) increments `attempts` on each takeover without a backoff and ends the row `failed` with `reason` `lease_expired` when the next takeover would reach the maximum, and a `max_attempts` row stores the maximum in `attempts`; a stale holder's late mark or release after a `lease_expired`
    failure updates zero rows and the row stays `failed`, and two relays racing on one expired row give one failure and one counter increment; all five partial indexes, the `user_id` index and the table `confirmation_intent_heads` exist (asserted from `pg_indexes`)
    and the purge
    queries use them (`EXPLAIN`); the purge deletes a `sent` row (by `sent_at`) and a `failed` row (by `failed_at`) older than the retention window and keeps a younger one; a stored pending
    `payload` is not readable in plaintext (the stored ciphertext holds no raw token and no recipient address, including inside the template context), is absent from
    the logs and is NULL after the mark, a relay send renders the same HTML as the
    fast path, a crash after the intent commit with the redelivery skipped by `processed_messages` is sent once by
    the relay with the stored token, and the purge deletes only a row the relay could not send
    before the longest token
    lifetime, keeps a younger one and raises the alert; double-delivery test sends one mail per `message_role` (the e-mail change sends both its mails and a retry of each is suppressed once
    `sent`); takeover and stale-token tests; crash-before-commit leaves no PostgreSQL token state and no intent and the retry sends one consistent link, crash-after-commit-before-send and crash-after-send-before-mark resend the same committed payload with
    the same `Message-ID`; the residual at-least-once window is documented; `tests/Integration/Persistence/SchemaTest.php` extended with `processed_messages`, `mail_deliveries`, `mail_relay_state` and `confirmation_intent_heads`
  - Ordering and stale events: registration and resend share the digest-first, post-commit owner protocol, because the user row commits before `UserRegisteredEvent` is handled and a resend needs only that row, so a delayed registration writer must not delete the digest of a mailed resend. `ResendEmailProcessor` (REST) and `ResendEmailMutationResolver` (GraphQL) both read the throttle
    state (`timesSent`, `allowedToSendAfter`) from the head token, loaded with `findByHash` on the head hash, and fall back to `findByUserId` only with no head row or an expired head digest; neither reads the owner key first.
  - Stale e-mail change event (US-ADR-19): the order is a per-user counter, because `occurredOn` has a resolution of one second. `User::requestEmailChange()` increments `users.email_change_seq` for every request and withdrawal (T14.3.3 wires it, see below); `EmailChangeRequestedEvent` carries it as `sequence` (a payload without it reads as 0).
    `EmailChangeRequestedEventSubscriber` first takes the user row `FOR NO KEY UPDATE` (it conflicts with itself, so subscribers of one user serialise; it takes the user row first and the request row it writes second, as `findForUpdate()` of T14.3.3 does, while the consume of cancel and confirm is a separate transaction that commits before they lock the user row, so no cycle and no
    deadlock), reads `users.email` and `users.email_change_seq` and skips the event, with no token,
    no intent and no mail,
    when `sequence < users.email_change_seq` or when `users.email` is no longer its `oldEmail`; an exact replay finds its own rows first and writes nothing (no request, no token, no mail; the consumer deduplication on `(event_id, event_type)` also catches it). The subscriber stores `request_seq = sequence` on the request row it writes (the guard of cancel and confirm below reads it).
    The counter lives on the user row, so an older event is rejected even when confirm or cancel has already consumed the request
    (they commit before the user update). A legacy event (0) is processed while the counter is 0, so two legacy events keep
    today's behaviour (the last processed wins), and it is skipped once a real request has incremented the counter. The column comes from the initial migration (T33.3.3 and T33.3.4, in wave 3 before S14.2), so T14.2.3 adds no ALTER TABLE. Files:
    `src/User/Application/Processor/ResendEmailProcessor.php`, `src/User/Application/Resolver/ResendEmailMutationResolver.php`, `src/User/Application/EventSubscriber/UserRegisteredEventSubscriber.php`, `src/User/Domain/Entity/User.php` (the counter field), `src/User/Domain/Event/EmailChangeRequestedEvent.php`, `src/User/Domain/Entity/EmailChangeRequest.php` and
    `EmailChangeRequestFactory::create()` (the `requestSeq` argument, written by the
    subscriber from the event's `sequence`),
    `src/User/Domain/Factory/Event/EmailChangeRequestedEventFactory.php` (reads the counter) and the `EmailChangeRequest` repository. The increment and the row lock are not part of this task: no transaction or outbox exists in wave 4 and `User` reaches the ORM in S33.4, so T14.3.3 adds them and the rule takes effect once S33.4 and S14.3 have merged (no new edge, no wave moves).
- **Task:** T14.2.4 Failure policy change per subscriber (`US-ADR-9`)
  - Files: `DomainEventMessageHandler`
  - Verify: tests for retry versus best effort
- **Task:** T14.2.5 Static check: every class implementing the handler or subscriber contracts declares a strategy
  - Files: `tests/Unit/Architecture/IdempotencyDeclarationTest.php` (reflection over container tags)
  - Verify: fails on a fixture without a declaration
- **Task:** T14.2.6 Double-delivery tests with the real database and in-memory transport, including both mails of the e-mail change with their retries, a crash after the intent commit whose redelivery is skipped by `processed_messages` (the relay sends the committed payload once), a crash before the handler commit (no token, no intent, no mail), a crash after the commit and
  before the send (the relay sends the committed payload, tokens unchanged), a resend between the intent and the send (the old confirmation intent ends `skipped`, with `payload` NULL and `sent_at` NULL, and only the new mail goes out), an expired or used reset token and an expired or replaced e-mail change request ending `skipped` unsent, a confirmation token saved to Valkey
  whose PostgreSQL commit fails (no mail, the token expires), a token-free notice that is neither skipped nor purged while unsent, a recipient-specific permanent rejection (550 `5.1.1`, 550 `5.2.1` and 550 `5.2.2` at `RCPT TO`, each ending the row `failed` at once with `permanent_rejection`, a token mail and a token-free notice alike), a `5.7.1` at `RCPT TO` that stays
  relay-wide and pending, a `552 5.3.4` and a `552 5.2.3` at the end-of-data dot that each end the row `failed` with `message_rejected` at once and are not counted by the breaker, a `554 5.7.1` at DATA that stays relay-wide and pending with `user_service_mail_relay_errors_total` `class` `config` incremented, the circuit breaker that counts `permanent_rejection` failures over
  the 600-second window across passes and turns the fifth into a relay-wide stop that leaves the
  row `pending`, the breaker that stays open across passes and pods (`mail_relay_state`) until a `RCPT TO` is accepted, with every rejection released as
  `rcpt_breaker` meanwhile, a row with the breaker open and no `RCPT TO` ever accepted that reaches `failed` with `rcpt_breaker_exhausted` and keeps its payload, `app:acknowledge-mail-failures --requeue` that resets it to `pending` with `attempts = 0` and a plain acknowledgement that clears the payload, a purge that clears the payload of an unacknowledged
  `rcpt_breaker_exhausted` token-mail row older than the longest token lifetime and keeps the row for the gauge, a `--requeue` that refuses such a NULL-payload row, a token-free notice row that stays requeueable, and at most four rows failed with `permanent_rejection` per window while
  `RCPT TO` acceptances continue elsewhere, two relay pods rejecting concurrently that never fail more than `MAIL_RELAY_RCPT_REJECTION_BREAKER − 1` rows with
  `permanent_rejection` per window (the decision serialised by `SELECT ...
  FOR UPDATE` on `mail_relay_state`), the single row `id = 1` present after the migration, and a late
  commit of an older event that cannot reorder the two timestamps (`GREATEST`), a recipient rejection on the fast path that releases the row to `pending` without `attempts + 1` and with `next_attempt_at
= now()` and is then classified by the relay under the breaker, a 535 authentication failure at AUTH (which stays retryable), a 530 or 534 reply, a TLS or connection error and an undecryptable payload that keep the row `pending` with its `payload` intact, `attempts` unchanged and `user_service_mail_relay_errors_total` incremented, and the same row sent after the credentials
  are fixed, a crash after the
  `failed` commit and before the counter increment that still raises the alert through `user_service_mail_deliveries_failed_unacknowledged`, including after a relay outage longer than any window, with `app:acknowledge-mail-failures` clearing it (`--event-id` clears every role of the event, `--message-role` with `--event-id` narrows it to the rows of that role, and
  `--message-role` alone is rejected; `--requeue` without `--event-id` is rejected too) and the purge keeping an unacknowledged
  `failed` row, a resend A whose PostgreSQL commit fails after an
  earlier link was sent (failure injection: the owner key is never written, the earlier link still confirms the user and its digest key was never deleted), a failed digest write that aborts the intent transaction with nothing committed and no mail, a failed post-commit owner write after which the link on the head intent still confirms, the previous link P is still rejected
  (the head is authoritative) and `user_service_confirmation_owner_write_failures_total` is incremented, a delayed owner write after the user's deletion (the subscriber has deleted the head and the rows, then the write recreates the owner key) that validates nothing: the confirmation fails with user not found and the relay ends the row `skipped`, the interleaving A commits, B
  commits and writes its owner key, then the delayed `saveOwner()` of A is skipped as stale (one case) or, with A having read its head before B committed, succeeds after B's owner write (a second case), with B's delete of the digest key of A failing (B stays current, and A is neither accepted by the confirmation lookup nor sent by the relay),
  the sequence save A, save B, commit and
  mail B, commit A in which A becomes the head and the link of B is rejected (the stated residual),
  a failed `saveOwner()` of resend B followed by a second resend, through the REST processor and through the GraphQL resolver (the throttle is read from the head token, so the second resend gets B's `allowedToSendAfter` and `timesSent`, not those of the older owner token), resend B that commits and mails before a delayed registration writer A fails its commit (B's digest key, link and
  head stay valid), and a late older
  `EmailChangeRequestedEvent`, by redrive or `app:replay-outbox`, that leaves the newer request, its link and its mails unchanged and writes no row,
  the same-second case (two requests within one second, then the late older event: the newer request wins; it runs once S33.4 and S14.3 have merged, like the aggregate cases of T14.2.6), two legacy events (sequence 0) with the newer one processed second (the newer one wins), a stored real sequence followed by a late legacy event (skipped; it runs once S33.4 and S14.3 have merged), the
  interleaving in which an older event pauses before it takes the user-row lock, a newer request commits and its event is processed, and the older event resumes (it takes the lock, reads the larger `email_change_seq` and is skipped, leaving the newer request and its link unchanged), a newer request that waits on the user-row lock while an older
  event holds it and commits after it (the older event, still the latest, is processed first; the newer event then replaces its request, so the newer request and its link stand; both cases run once S33.4 and S14.3 have merged),
  the confirm interleaving (confirm deletes the request and commits, a delayed older event reads the old `users.email` and no request row, then the user update commits: the event is skipped by its sequence, and a late event of a withdrawn or cancelled request is skipped too, and a replay of the latest event after confirm and before the user update commits writes nothing, and a stale
  confirm whose consume succeeded but whose handler runs after the user changed (a newer request committed while the older request row still exists because the newer event is not yet processed, or the confirm's consume committed before a newer request or a withdrawal) is rejected with `EmailChangeSupersededException` (409); a confirm after the newer event replaced the request, after a
  cancel or after a withdrawal fails earlier at the consume (`EmailChangeTokenNotFoundException`); the expired and duplicate-address variants of those two windows are rejected the same way, because the check runs before those branches; a stale cancel whose consume succeeded before a newer request committed (including the window where the newer event is not yet processed) or before a
  withdrawal is rejected with `EmailChangeSupersededException` (409) the same way, and so are a stale cancel and a stale expired or duplicate-address confirm after a repeat request to the same new address (it bumps the counter and replaces the request row), in both windows, while the different-address and withdrawal cases stay, and a legacy request (`request_seq` 0) is accepted while
  the counter is 0 and rejected after any real request, withdrawal or cancel; legacy A consumed, legacy B stored, then A's cancel or confirm: B's request and link are unchanged when B is to a different address (the `pending_email` equality rejects A, and the handlers no longer delete by user); in the same-address case B's link does not stay usable and the residual is: if A is confirmed,
  the address is applied and B's link then fails the
  guard with 409, harmlessly; if A is cancelled, the pending change is cleared, the counter goes to 1 and B is rejected with 409, so the user asks again; an expired or duplicate-address confirm leaves the pending change cancelled after the 400 (expired) or 409 (`DuplicateEmailException`) response (no pending address without
  a request); each request rejected with `EmailChangeSupersededException`
  (409) leaves the user, the newer request, its link and the counter
  unchanged; it runs once
  S33.4 and S14.3 have merged),
  two concurrent resends that both fail their commits (failure injection: the originally mailed link still confirms the user), a Valkey error in the post-commit delete of a successful resend (the old key stays and the old link is rejected, because it is not on the head), a successful resend after which the older link is rejected,
  the interleaving P mailed, R1 and R2 commit out of their save order and R3 fails its commit (the head row lock serialises the intents, a mailed link, the one on the head intent, still confirms the user, and the digest on the head is never deleted), a `UserDeletedEvent` that deletes the user's `confirmation_intent_heads` row and
  `mail_deliveries` rows but keeps an unacknowledged `failed` row, which holds only its user id and metadata (an `rcpt_breaker_exhausted` row has its kept payload cleared), until it is acknowledged and then purged (a second delivery is a no-op and another user's rows stay), a pending row of a deleted user that the relay ends `skipped` before the subscriber has run and a
  `claimed` row mid-send that still goes out (the residual), a writer that skips a user
  which no longer exists, an event (the `PasswordChangedEvent` notice included) that is redriven after the user's delete and writes no row, a delete racing a writer (the `FOR KEY SHARE` read makes the delete wait, so no orphan head row remains) and the cleanup safety net that removes a head row whose user is gone, the no-head race (a registration and an immediate resend with
  no head row both insert,
  the later commit wins the head and the earlier link is rejected once the head names the later token), a concurrent successful resend B between the save and the
  failed commit of A (B stays current, its mail is sent and its digest key is not deleted),
  two concurrent resends whose intents commit under the head row lock, where the row whose intent is no longer the head and whose token is not on the head ends `skipped`, a payload encrypted under the previous mail key that is still decrypted and sent after the swap, the relay start-up and readiness check that fails while a row carries a key id with no configured key (so
  the previous key cannot be removed early),
  and a 2FA secret that still decrypts after a mail key rotation, a row that reaches `MAIL_DELIVERY_MAX_ATTEMPTS` and ends `failed` with the existing backoff (storing the maximum in `attempts`), a row whose
  send keeps outliving the lease, each takeover incrementing `attempts` without a backoff, that ends `failed` with `reason` `lease_expired` when the next takeover would reach the maximum, a stale holder's late mark or release after that failure updating zero rows and leaving the row `failed`, two relays racing on one expired row giving one failure and one increment, a temporary
  4xx that keeps retrying, the failed
  counter incrementing with its `reason`, and a crash between `send()` and the mark (the second attempt after lease expiry sends again and carries the same `Message-ID`: asserted as the accepted residual), a fast-path handler that finds a live lease or a lost claim race and only acknowledges,
  and relay-rule tests: the lease is longer than the
  SMTP timeout plus a margin, the first release waits `backoff(1) = base`, each later release doubles and the wait stops at the cap (`next_attempt_at = now() + backoff(attempts + 1)` on the old row), and the relay polls only due `pending` rows and expired `claimed` rows
  - Files: `tests/Integration/Messaging/DoubleDeliveryTest.php`
  - Verify: one effect per message

AC: Given a message delivered twice, When handled, Then the database effect happens once and the mail-delivery claim sends no second mail while the record is `sent` or its lease is live. E-mail delivery is at-least-once in the residual crash window (accepted risk R8). Given an e-mail change that sends a confirmation to the new address and a notice to the old one, When the first
is marked sent, Then the second is still sent, and Given a crash before the intent commit, When the message is retried, Then step 0 runs again and the mail is sent with a token that matches the stored one, and Given a crash after the intent commit, When the retry is skipped as already processed, Then the relay sends the committed mail once with the stored token. Given a stored
pending payload, When the table is read directly, Then it is not readable in plaintext. Given a recipient that the SMTP server rejects permanently on `RCPT TO` (550, 551 or 553), a row that reaches `MAIL_DELIVERY_MAX_ATTEMPTS`, or a row whose send keeps outliving the lease, When the relay sends or takes over, Then the row ends `failed`, no further attempt is made and the failed
counter increments. Given
a handler without an
idempotency key, When the static check runs, Then it fails. Given S14.2 merged before S33.4, When the aggregate-effect double-delivery cases of T14.2.6 are due, Then they run once S33.4 has merged (the atomicity window of `US-ADR-9`: bounded by that merge, no production switch inside it, at-least-once as today).

### S14.3 Kafka through the shared transport and `user.events.v1`

Org: 5 days · P3 wave 5 · Depends on: S14.2, S13.6, S5.2, S14.4 (repo adds S33.7 for the cleanup CronJob entries of T14.3.3, the mail purge of T14.2.3 and the outbox purge; S33.7 is wave 4, so no wave moves)
(T14.4.6 must move `BrokerCheckSubscriber` off SQS before LocalStack is deleted in T14.3.6; S14.4 depends only on S13.5, so there is no cycle and S14.4 sits in wave 3) (repo adds S33.4: the outbox row is written in the
same PostgreSQL transaction as the aggregate, so the aggregates must already be on the ORM; the
story slides to wave 5 with no critical-path effect, finding F13, IR-U03) · Human-only: no · Traces: FR-58 · Repo req: US-FR-6

- **Task:** T14.3.1 Require the shared transport package (`ext-rdkafka` is already required in `composer.json` and installed by the `Dockerfile`; images stay multi-arch, the arm64 node decision being superseded by the amd64 Contabo nodes)
  - Files: `composer.json`, `Dockerfile`
  - Verify: `make build` on both architectures
- **Task:** T14.3.2 Transports and routing per `US-ADR-9`, `auto_setup: false`, retry and DLQ topics, removal of the seven transport DSN env keys (five SQS keys of the three primary and two failure transports, plus the two Redis relay keys `NOTIFICATION_EVENTS_TRANSPORT_DSN` and `FAILED_NOTIFICATION_EVENTS_TRANSPORT_DSN`) and the seven transports of `messenger.yaml`
  (`send-email`, `insert-user-batch`, `domain-events`, `notification-events` and the three `failed-*`)
  - Files: `config/packages/messenger.yaml`, `.env`, `.env.test`, `config/packages/load_test/messenger.yaml`
  - Verify: `make start` with Kafka
- **Task:** T14.3.3 Outbox: events recorded by aggregates are written to `outbox_messages` inside the command transaction; relay worker publishes with key = user id, at least once, with `enable.idempotence=true` on the producer; replaces `ResilientAsyncEventDispatcher`, `MessengerAsyncEventDispatcher` and `SqsDispatchFailureMetric*`; the outbox row is built from the token-free
  event (the three token events carry the user id and the token id, T14.2.3), so there is nothing to filter and no raw token reaches `outbox_messages`; the outbox relay worker also runs the mail relay command `app:relay-mail-deliveries` that T14.2.3 creates in S14.2 together with its `--once` option (one pass over the due mail rows, then exit, used by the Behat reset step), in
  the `worker-outbox` Deployment of `deploy/chart/templates/worker-outbox.yaml` (created by T14.2.3) with the `mail-relay` container, so S14.2 does not wait for S14.3 or S14.8 and no second runner is added; published rows are kept for `OUTBOX_PUBLISHED_RETENTION_DAYS` (default 14, the recovery window of the 14-day dead-letter retention of `US-ADR-19`) and purged by a fourth
  cleanup command, `app:cleanup-published-outbox`, in the cleanup CronJob of T33.7.2 (T14.3.3 adds its entry, and the entry of the mail purge `app:cleanup-stale-mail-deliveries` of T14.2.3,
  to the values of that CronJob once T33.7.2 exists, so S14.3 depends on S33.7 and not the reverse; S14.2 adds no entry), and the replay command `app:replay-outbox --from --to` (optionally `--event-type` and `--dry-run`) republishes the rows whose `published_at` lies in the window with the
  original `event_id`, `event_type` and key and leaves `published_at` unchanged, consumers deduplicating the repeat
  - Files: `src/Shared/Infrastructure/Command/{CleanupPublishedOutboxCommand,ReplayOutboxCommand}.php` (in the directory acknowledged for T14.17.2), `src/Shared/Infrastructure/Bus/Event/Async/*`, command bus transaction middleware wiring in `config/services.yaml`, `UpdateUserCommandHandler`, `CancelEmailChangeCommandHandler`, `ConfirmEmailChangeCommandHandler`,
    `src/User/Application/Resolver/ConfirmEmailChangeMutationResolver.php` and `AbstractEmailChangeTokenMutationResolver.php` (the confirm resolver reads the dispatch result; the shared `__invoke()` ignores it today), `src/User/Application/DTO/ConfirmEmailChangeCommandResponse.php` (new, implements `CommandResponseInterface`, read by the confirm resolver from
    `CommandBusInterface::dispatch()`), `src/User/Domain/Exception/EmailChangeSupersededException.php` (new, mapped to 409 Conflict next to `EmailChangeTokenExpiredException` in `config/services.yaml`, `config/api_platform/resources/User.yaml` and
    `config/api_platform/resources/EmptyResponse.yaml`), `User::cancelEmailChange()` and
    `UserRepositoryInterface::findForUpdate()` with its ORM implementation (the e-mail change
    sequence, see below), `migrations/Version<timestamp>OutboxMessages.php` (new, with a partial index on `published_at` where it is not null)

  - E-mail change sequence (T14.2.3, US-ADR-19): in the transaction `UpdateUserCommandHandler` re-reads the user (`$command->user` is already loaded) with the pessimistic write lock `UserRepositoryInterface::findForUpdate(string $id): ?UserInterface`, then applies the update and `User::requestEmailChange()` increments `email_change_seq` for every request and every withdrawal; the event
    carries it. The token consume of the cancel path stays in the resolver; `CancelEmailChangeCommandHandler` re-reads the user with `findForUpdate()` and checks first that `users.email` equals the consumed request's `oldEmail` and `users.email_change_seq` equals its `request_seq`, meaning no request, withdrawal or cancel since this one; a row written from an event with a sequence
    carries `request_seq` of at least 1, because every new store follows a counter bump, so it never reads as 0; a legacy or imported row (an event without a sequence, in flight at the deploy) has `request_seq` 0 and is accepted only while the counter is 0 and `users.pending_email` equals its `newEmail`, and the equality rejects it after any real request, withdrawal or cancel; otherwise
    it throws `EmailChangeSupersededException` (409 Conflict) and changes nothing, with no counter bump and no delete. Only then does `User::cancelEmailChange()` run and increment the counter in the command transaction, which also saves
    the user; the consume already deleted the consumed row and the guard rejects any newer sequenced request and any legacy request to a different address. A same-address legacy row can still exist (the recorded residual), and a delete by user would remove it, so the handlers no longer delete by user; the consumed row is already gone, so a cleanup by its token hash is a no-op and a legacy
    row stored later is untouched. `ConfirmEmailChangeCommandHandler` re-reads the user with `findForUpdate()` in its command transaction and checks first,
    before the expiry and duplicate-address branches, that
    `users.email` equals the consumed request's `oldEmail` and `users.email_change_seq` equals its
    `request_seq`, meaning no request, withdrawal or cancel since this one; a row written from an event with a sequence carries `request_seq` of at least 1, because every new store follows a counter bump, so it never reads as 0; a legacy or imported row (an event without a sequence, in flight at the deploy) has `request_seq` 0 and is accepted only while the counter is 0 and
    `users.pending_email` equals its `newEmail`, and the equality rejects it after any real request, withdrawal or cancel; otherwise it throws `EmailChangeSupersededException` (409 Conflict) and changes nothing. The expiry and duplicate-address branches, which cancel the pending change, run only after that check, on the locked user, and do not throw inside the command transaction (a
    rollback would undo the cancellation after the consume committed): the handler cancels, saves and returns a `ConfirmEmailChangeCommandResponse` that the resolver turns into `EmailChangeTokenExpiredException` or `DuplicateEmailException` after the dispatch, so the cancellation survives the error response. The handler always returns `ConfirmEmailChangeCommandResponse` (outcome
    applied, expired or duplicate address); `ConfirmEmailChangeMutationResolver` narrows it with `CommandResponseTypeGuard::expect()`, as `SignInCommandDispatcher` does, and throws for the two rejection outcomes. The shared `AbstractEmailChangeTokenMutationResolver::__invoke()` ignores the dispatch result today, so the confirm resolver needs its own override or a hook. Cancel and
    confirm: the handlers no longer delete by user; the consumed row is
    already gone, so a cleanup by its token hash is a no-op and a legacy row stored later is untouched.
    `completeEmailChange()` does not
    bump the counter. This
    needs the ORM `User`
    (S33.4) and this task's transaction, so no new edge.
  - Verify: crash-before-publish test: no event lost after relay restart; a duplicate carries the same `event_id`; the outbox row of each of the three token events holds no token; the outbox relay worker runs the mail relay loop of T14.2.3 next to the outbox publishing; `tests/Integration/Persistence/SchemaTest.php` extended with `outbox_messages`; the purge deletes only
    published rows older than the retention and keeps unpublished and newer rows; the replay republishes the rows of a `published_at` window with the original `event_id`, `event_type` and key, leaves `published_at` and rows outside the window unchanged, and a second run is a no-op for the consumers

- **Task:** T14.3.4 `user.events.v1` payload and schema contract (envelope from `contracts/event-envelope/`), allow-list of fields (OQ-1), UUID v7 event id; the envelope is built from the token-free events, so there is nothing to filter and the three token events have no token field
  - Files: `src/Shared/Infrastructure/Bus/Event/Async/DomainEventEnvelopeFactory.php`, `contracts/user.events.v1.schema.json` (new)
  - Verify: schema contract test; PII test (the envelopes of the three token events hold no token)
- **Task:** T14.3.5 Topics declared for the `kafka-provision` Job, with replication factor and `min.insync.replicas` taken from values per environment, as the provision Job reads them: prod 3 and 2 on the three brokers, test 1 and 1 on the one broker (producers use `acks=all`; there is no Kafka backup, disaster recovery is the outbox replay)
  - Files: `deploy/chart/values.yaml` (`kafka.topics`, `kafka.acls` prefix `user.` plus a write grant on the existing topic `notifications`, a platform dependency; retry and DLQ topics `user.notifications.v1.retry` and `.dlq`)
  - Verify: helm-unittest
- **Task:** T14.3.6 Keep the existing compose Kafka (KRaft, `apache/kafka:4.1.1`), pin it by digest, add the provisioning script; delete LocalStack service and `init-aws.sh`; the SQS references that stay until T14.5.2 are not touched here: the `when@dev` `SqsClient` block of `config/services.yaml` (lines 790 to 809, `LOCALSTACK_PORT`), `AWS_SQS_ENDPOINT_BASE` and
  `LOCALSTACK_PORT` in `.env`, and `tests/Unit/Config/SqsClientConfigTest.php`
  - Files: `docker-compose.override.yml`, `docker-compose.load-tests.yml`, `infrastructure/docker/php/init-aws.sh`, `Makefile` service lists, `.github/workflows/infection.yml`, `docker-compose.schemathesis.yml`, `docker-compose.memory-tests.yml` (their `localstack` services and the `init-aws.sh` mount), `scripts/schemathesis-validate.sh` (line 157: drop `localstack` from the
    `up --detach --wait` service list)
  - Verify: `make start`, `make behat`, `make schemathesis-validate`, `make memory-tests`; `.github/workflows/memory-tests.yml` (it sets `COMPOSE_FILE=docker-compose.yml:docker-compose.memory-tests.yml` and runs `make memory-tests`)
- **Task:** T14.3.7 Tests with Kafka: key equals user id, retry and DLQ routing, outbox row written once per event in the aggregate transaction, relay at-least-once with a stable `event_id`, consumer deduplicates by the pair `(event_id, event_type)` (`US-ADR-9`, Event identity); a command that publishes several events under one `event_id` (the confirm e-mail change command:
  three events) has every event processed, and a redelivery of each is suppressed
  - Files: `tests/Integration/Messaging/*`, `features/user_operations.feature` (event observed)
  - Verify: green
- **Task:** T14.3.8 Map `notification-events` and `failed-notification-events` onto the shared transport and the outbox (`US-ADR-9`, F16): `PublishAccountNotificationMessage` becomes an outbox row, the relay writes the `notifications` record unchanged (JSON `BusEnvelope`, key = user id, 64 KiB limit, UUID v5 envelope id), drop the Redis relay transports, the two Redis DSN keys,
  the `messenger-consume-notification-events` supervisor program and `RdKafkaBusEnvelopePublisher` unless it stays the publisher behind the outbox for this route; keep `ACCOUNT_NOTIFICATIONS_ENABLED`
  - Files: `config/packages/messenger.yaml`, `config/packages/load_test/messenger.yaml`, `config/services.yaml` (lines 101 to 138), `src/User/Application/MessageHandler/PublishAccountNotificationMessageHandler.php`, `src/Shared/Infrastructure/Bus/Event/Kafka/*`, `infrastructure/supervisor/supervisord.conf`, `.env`, `.env.test`
  - Verify: record contract test against `BusEnvelopeEncoder`; a broker outage test (request succeeds, row published after recovery); kill switch test
- **Task:** T14.3.9 Broker outage and restore tests (audit row US-P-15): with the broker stopped for 15 minutes, registrations still succeed, `outbox_messages` accumulates and the relay publishes every row in order when the broker returns; consumers deduplicate by `(event_id, event_type)` when a volume snapshot of the topics (S29.7) is restored and the same records arrive again
  - Files: `tests/Integration/Messaging/BrokerOutageTest.php` (new), `tests/Integration/Messaging/SnapshotReplayTest.php` (new)
  - Verify: no event lost, order kept, one effect per `(event_id, event_type)`

AC: Given a user change, When saved, Then `user.events.v1` carries the event with the user id as key. Given an account notification event, When saved with `ACCOUNT_NOTIFICATIONS_ENABLED` on, Then the topic `notifications` receives the same record as today and a broker outage does not fail the request. Given
a crash before publish, When the relay restarts, Then the event is published (none lost) and any duplicate carries the same `event_id` and `event_type`, which consumers deduplicate as a pair; Given a command that publishes three events under one `event_id`, When they are consumed, Then all three are processed and a redelivery of each is suppressed. Given the broker down for 15
minutes, When users register, Then every registration succeeds and the relay publishes all events in order afterwards (T14.3.9). Dead-letter retention and the redrive command belong to S14.17.

### S14.4 Prometheus metrics, health check and JSON logs

Org: 3 days · P3 wave 3 · Depends on: S13.5 · Human-only: no · Traces: FR-58, FR-54 · Repo req: US-FR-7, US-FR-8

- **Task:** T14.4.1 One-day spike: APCu adapter for web workers, Valkey adapter or OTLP for consumers; record the choice
  - Files: `docs/performance.md` note
  - Verify: recorded
- **Task:** T14.4.2 `PrometheusBusinessMetricsEmitter` implementing `BusinessMetricsEmitterInterface`; alias switched
  - Files: `src/Shared/Infrastructure/Observability/Emitter/`, `config/services.yaml`
  - Verify: metric names and labels asserted
- **Task:** T14.4.3 Delete EMF (53 files under `src/Shared/**/Observability/**` that are EMF-specific, `EmfLogFormatter`, `AWS_EMF_NAMESPACE`) and keep the metric value objects still used
  - Files: `src/Shared/Infrastructure/Observability/**`, `.env`
  - Verify: `make psalm`, coverage 100
- **Task:** T14.4.4 `/metrics` on the management listener; not part of `deploy/routes/user-service.json`
  - Files: `Caddyfile.prod`
  - Verify: scrape test
- **Task:** T14.4.5 JSON logs with trace id and PII scrub (#471 scope for touched paths): `JsonLogFormatter` replaces `EmfLogFormatter` in the existing `Formatter` directory
  - Files: `config/packages/monolog.yaml`, `src/Shared/Infrastructure/Observability/Formatter/JsonLogFormatter.php`
  - Verify: log-line test
- **Task:** T14.4.6 `BrokerCheckSubscriber` to a Kafka metadata check; `DBCheckSubscriber` in S33.10
  - Files: `src/Internal/HealthCheck/Infrastructure/EventSubscriber/BrokerCheckSubscriber.php`
  - Verify: unit and Behat
- **Task:** T14.4.7 Grep gate `no-emf-check`
  - Files: `Makefile`
  - Verify: fails on fixtures
- **Task:** T14.4.8 **[protected]** `deptrac.yaml` layers `Prometheus` and `OpenFeature` added, requested through the label
  - Files: `deptrac.yaml`
  - Verify: `make deptrac`
- **Task:** T14.4.9 `observability-instrumentation` skill is stale after this story; report to maintainers
  - Files: run summary of the PR
  - Verify: noted
- **Task:** T14.4.10 Operability metrics for S14.15: `user_service_outbox_pending`, `user_service_outbox_oldest_age_seconds`, `user_service_mail_delivery_backlog` (claims older than the lease), `user_service_mail_delivery_oldest_due_age_seconds` (age in seconds of the oldest due `pending` or expired `claimed` row), `user_service_mail_deliveries_purged_total` (rows deleted by
  the mail purge), `user_service_mail_deliveries_failed_total{subscriber,message_role,reason}` (rows that end `failed`, `reason` `permanent_rejection`, `message_rejected`, `max_attempts`, `lease_expired` or `rcpt_breaker_exhausted`), `user_service_confirmation_owner_write_failures_total` (failed post-commit owner writes), the gauge
  `user_service_mail_deliveries_failed_unacknowledged{reason}` (count of rows `status = 'failed' AND acknowledged_at IS NULL` per
  `failed_reason`, read on each
  relay pass; the alert source) and
  `user_service_mail_relay_errors_total{class}` (`auth`, `config`, `connection`, `decrypt`, `rcpt_breaker`),
  `user_service_worker_heartbeat_age_seconds`, `user_service_signin_total{outcome}`, `user_service_lockouts_total`; bounded labels, no user id
  - Files: `src/Shared/Infrastructure/Observability/Emitter/`, `src/Shared/Infrastructure/Observability/EventSubscriber/`
  - Verify: metric names and labels asserted

AC: Given a request, When logged, Then the line is JSON with a trace id and no PII. Given EMF classes, When
the grep gate runs, Then CI fails.

### S14.5 SMTP mail and AWS dependency removal

Org: 3 days · P3 wave 6 · Depends on: S14.3 · Human-only: no · Traces: FR-58, FR-54 · Repo req: US-FR-9

- **Task:** T14.5.1 Remove `symfony/amazon-sqs-messenger`, `symfony/amazon-mailer` and `aws/aws-sdk-php`, add `async-aws/s3` and port `S3ClientFactory` and `S3AvatarStorage` (F15) to it; `async-aws/s3` is an S3-protocol client used against Cloudflare R2 with no AWS IAM credentials (it authenticates to R2 with an R2 S3 API token, and the goal is to remove the AWS SDK and the
  IAM credentials, not every storage credential); the org v1.3 row "keep the AWS SDK out" is read as excluding `aws/aws-sdk-php`, a reading reported
  to the org for confirmation, so OQ-8 stays open pending that confirmation and the plan proceeds with `async-aws/s3` meanwhile; it requires only `php`, a few `ext-*` and `async-aws/core`, so it does not pull in `aws/aws-sdk-php`
  - Files: `composer.json`, `composer.lock`
    - Verify: `composer audit`, composer gate; `composer why aws/aws-sdk-php` prints nothing

- **Task:** T14.5.2 Remove `Aws\Sqs\SqsClient` services (default and three local test variants) and AWS env keys
  - Files: `config/services.yaml` (line 635 and lines 790 to 809), `.env` (`AWS_SQS_ENDPOINT_BASE`, `LOCALSTACK_PORT`), `.env.test`, `tests/Unit/Config/SqsClientConfigTest.php`
  - Verify: boot clean
- **Task:** T14.5.3 SMTP DSN documented and set through the chart (Secret)
  - Files: `docs/advanced-configuration.md` (replace the SES task-role section), `deploy/chart/values.yaml`
  - Verify: mail integration test with MailCatcher
- **Task:** T14.5.4 Remove LocalStack and AWS service lists from make targets and workflows
  - Files: `Makefile`, `docker-compose.override.yml`, `.github/workflows/*.yml`
  - Verify: `make ci`
- **Task:** T14.5.5 **[protected]** `deptrac.yaml`: remove the `Application -> Aws` ruleset entry, the whole `Aws` layer and the `Infrastructure -> Aws` entry, and add an `AsyncAws` layer narrowed to the avatar-store paths (`S3ClientFactory`, `S3AvatarStorage`); requested through the label
  - Files: `deptrac.yaml`
  - Verify: `make deptrac`
- **Task:** T14.5.6 Gate `no-aws-check`: no `aws/`, `Aws\`, `amazon-`, `AWS_`, `ecr` in composer, src, config, compose (workflow exceptions are removed in S14.13; the gate has no exception, and its patterns are anchored so that `async-aws/*` and `AsyncAws\` do not match while `aws/aws-sdk-php` and `Aws\` do: `"aws/` with its opening quote in the composer files and `\bAws\\` in
  PHP; the anchors let `async-aws/s3` through on purpose, because it is the S3-protocol client with no AWS IAM credentials that the reading above allows)
  - Files: `Makefile`
  - Verify: fails on fixtures
- **Task:** T14.5.7 `workspace.dsl`: replace `sqs` and `ses` components by Kafka and SMTP
  - Files: `workspace.dsl`, `workspace.json`
  - Verify: `structurizr-architecture-sync`

AC: Given `MAILER_DSN`, When a mail is sent in test, Then it is delivered. Given any AWS package in
`composer.json`, When the gate runs, Then CI fails.

### S14.6 OpenFeature with GO Feature Flag

Org: 3 days · P3 wave 3 · Depends on: S9.6, S28.5, S14.1 · Human-only: no · Traces: FR-58, FR-75 · Repo req: US-FR-10

| Task                                                                                                               | Files                                                                                      | Verify                      |
| ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | --------------------------- |
| T14.6.1 SDK and provider from S28.5; evaluator port and adapter (`US-ADR-12`)                                      | `composer.json`, `src/Shared/Application/Provider/`, `src/Shared/Infrastructure/Provider/` | unit tests, relay-down test |
| T14.6.2 Flag definitions with default off                                                                          | `deploy/flags/test.yaml`, `deploy/flags/prod.yaml`                                         | `make flags-lint`           |
| T14.6.3 `flags-lint` target using the platform schema (schema, default off, no removal while referenced in `src/`) | `scripts/flags_lint.py` (new), `Makefile`                                                  | fixtures fail               |
| T14.6.4 **[protected]** `deptrac.yaml` layer for `OpenFeature\` (bundled with T14.4.8)                             | `deptrac.yaml`                                                                             | `make deptrac`              |

AC: Given the relay down, When a flag is evaluated, Then the default off is used. Given `flags-lint`, When a
flag is removed while referenced, Then it fails.

### S14.7 Chart, values, Tilt, route file, CORS and workflows

Org: 3 days · P3 wave 3 · Depends on: S7.11, S14.1, S7.7 (repo adds the earlier platform stories S36.1 for T14.7.9, S36.41 for T14.7.10, S36.28 and S36.32 for T14.7.11) · Human-only: no · Traces: FR-58 (repo adds FR-81, FR-88) · Repo req: US-FR-11, US-FR-35, US-FR-38, US-FR-45

- **Task:** T14.7.1 Thin chart over `vilna-service` (dependency pinned by version and digest in `Chart.lock`)
  - Files: `deploy/chart/Chart.yaml`, `Chart.lock`, `templates/all.yaml`
  - Verify: `helm template` passes admission fixtures
- **Task:** T14.7.2 Values and typed schema: web Rollout, resources sized for the shared three-node cluster (three Cloud VPS 8 nodes of 8 vCPU and 24 GB shared by every service, with the namespace quota), the namespaces `user-service` and `user-service-test`, the avatar-store settings of the web pods only (the R2 account endpoint in an endpoint env and one bucket per
  namespace, with the per-namespace R2 S3 API token as a SealedSecret holding the access key id and secret), the NetworkPolicy ingress to the web pods only from the `api-gateway` namespace, plus the metrics scrape from
  `observability` and the service's own verify and smoke Jobs (an accepted residual: they reach the auth routes with synthetic accounts in the service's own namespace, so any `source_ip` they produce is not a real client; the edge overwrites the client address from `CF-Connecting-IP`, the gateway writes `X-Forwarded-For`, and `TRUSTED_PROXIES` holds the cluster pod CIDR), HPA
  bounds, probes `/healthz`, `/api/health`, env (non-secret), Secret refs, `frontendBaseUrl`, kafka topics, flags relay URL
  - Files: `deploy/chart/values.yaml`, `values-{local,test,prod}.yaml`, `values.schema.json`
  - Verify: missing key fails render
- **Task:** T14.7.3 CORS from `frontendBaseUrl`: `CORS_ALLOW_ORIGIN` regex and `FRONTEND_BASE_URL`
  - Files: chart ConfigMap values, `config/packages/nelmio_cors.yaml` unchanged
  - Verify: `features/cors.feature` extended: unlisted origin rejected
- **Task:** T14.7.4 Route file generated from the OpenAPI spec and GraphQL endpoint; excludes `/metrics` and `/healthz`
  - Files: `deploy/routes/user-service.json`, `scripts/routes_check.py` (new), `Makefile` `routes-check`
  - Verify: check fails if a spec path is missing
- **Task:** T14.7.5 `deploy/Tiltfile` fragment: `docker_build` target `frankenphp_prod`, helm with `values-local.yaml`, port forwards
  - Files: `deploy/Tiltfile`
  - Verify: `tilt ci` in the local k3d (E10)
- **Task:** T14.7.6 Workflows `ci.yml`, `publish.yml` (paths-ignore `deploy/chart/release.yaml`), `promote.yml` calling the bootstrap reusable workflows; `release.yaml` is never edited by hand
  - Files: `.github/workflows/ci.yml`, `publish.yml`, `promote.yml`
  - Verify: template-conformance check from E13 S13.4
- **Task:** T14.7.7 Chart tests
  - Files: `deploy/chart/tests/*.yaml` (helm-unittest), `Makefile` `chart-test`, `chart-lint` (new)
  - Verify: green
- **Task:** T14.7.8 Sealed secret placeholders and README for sealing (values only; sealing is S14.10; the placeholders include the per-namespace R2 S3 API token of the web pods)
  - Files: `deploy/chart/sealed/{test,prod}/README.md`
  - Verify: n/a
- **Task:** T14.7.9 Publish precondition (audit row US-P-4): target `ci-release` runs `make start`, then `$(MAKE) ci`, then `git diff --exit-code`, which keeps the gate of `publish-poc-images.yml` (`make start; make ci; git diff --exit-code`); `publish.yml` passes `quality_target: ci-release`; the quality job has no cloud or registry credentials; a caller that omits the input
  fails `ci.yml`; the release record carries the quality run id (S36.1 T36.1.3)
  - Files: `Makefile` (`ci-release`, new), `.github/workflows/publish.yml`, `tests/CLI/bats/make_test_tests.bats`
  - Verify: Bats: `ci-release` runs `ci` and the diff check; fixture with a failing target publishes nothing
- **Task:** T14.7.10 Reviewer-gated promotion (audit row US-P-36): `promote.yml` sets the per-service switch of S36.41, so the job targets the `prod` environment with a required reviewer who is not the dispatcher; other services stay automatic; the expedited path records actor, reason and commit and keeps the reviewer; the owner decides the final set (OQ-10)
  - Files: `.github/workflows/promote.yml`, `docs/operational.md`
  - Verify: workflow test of S36.41: promotion waits for the reviewer
- **Task:** T14.7.11 Review and install checks (audit row US-P-35): `ci.yml` calls the rendered-manifest-diff step of S36.28 and the ephemeral k3d install of S36.32 on every pull request
  - Files: `.github/workflows/ci.yml`
  - Verify: one diff comment per pull request; k3d install green
- **Task:** T14.7.12 No stateful object in the chart (audit row US-P-13): a chart test fails when the render holds a `StatefulSet`, a `PersistentVolumeClaim` or a CNPG `Cluster`; PostgreSQL, Valkey and Kafka state belong to the platform (volumes on the `local-path` storage class over NVMe, no storage class named in the chart), whose `Prune=false,Delete=false` rule and
  admission policy are S36.27; no pull-request preview environment exists for this service (P-D2)
  - Files: `deploy/chart/tests/no_state_test.yaml`
  - Verify: helm-unittest

AC: Given the chart, When rendered, Then it passes admission fixtures. Given a CORS origin not listed, When
a browser calls, Then it is rejected. Given a merged commit whose `make ci-release` fails, When `publish.yml`
runs, Then no image is built, signed or pushed and `deploy/ci` is red. Given a promotion of user-service, When it
is ready, Then it waits for a reviewer other than the dispatcher. Given a chart that renders a `StatefulSet`,
When the chart tests run, Then they fail.

### S14.8 Workers and PreSync migrations

Org: 3 days · P3 wave 4 · Depends on: S14.7, S33.3 (repo adds S14.2 for T14.8.4, which removes the supervisor files that T14.2.3 edits; T14.8.4 starts after S14.2, so either story order merges cleanly) · Human-only: no · Traces: FR-58 · Repo req: US-FR-12

| Task                                                                                                                                                                                                                                                                | Files                                                                           | Verify                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | ---------------------------------- |
| T14.8.1 Worker Deployments `worker-registrations` and `worker-events` (`worker-outbox` is T14.2.3) with fixed replicas, `--time-limit`, termination grace, the label `vilna.io/egress=external` and the SES SMTP SealedSecret (`MAILER_DSN`) for the fast-path send | `deploy/chart/templates/workers.yaml`, values                                   | helm-unittest: one Deployment each |
| T14.8.2 Downstream-free liveness: heartbeat file touched by a Messenger worker listener; exec probe                                                                                                                                                                 | `src/Shared/Infrastructure/EventSubscriber/WorkerHeartbeatSubscriber.php` (new) | unit test                          |
| T14.8.3 PreSync Job `migrate` with expand-only enforcement; the DSN host is `<cluster>-rw`, never the Pooler (org C4, `US-ADR-7`); a helm-unittest fails if the Job points at the Pooler                                                                            | `deploy/chart/templates/job-migrate.yaml`                                       | render test; lint fixtures         |
| T14.8.4 Retire supervisord image stage and files after the chart exists                                                                                                                                                                                             | `Dockerfile` (`app_workers`), `infrastructure/supervisor/**`                    | `make build`                       |
| T14.8.5 Contract-step rejection in review: `migration-lint` fails a drop or rename in a release that also needs the old column                                                                                                                                      | `scripts/migration_lint.py`                                                     | fixture                            |

T14.2.3 creates `deploy/chart/templates/worker-outbox.yaml` with the `worker-outbox` Deployment and its `mail-relay` container; T14.8.1 creates `workers.yaml` for `worker-registrations` and `worker-events` only, so neither story depends on the other's merge order.

AC: Given the chart, When rendered, Then each worker has its own Deployment. Given a contract migration in
the same release, When reviewed, Then it is rejected. Given the rendered chart, When the migrate Job's DSN host
is read, Then it is `<cluster>-rw` and a helm-unittest fails if it points at the Pooler.

### S14.9 Behat and integration suites on PostgreSQL 19

Org: 2 days · P3 wave 7 · Depends on: S33.10 · Human-only: no · Traces: FR-58, FR-66 · Repo req: US-FR-13

| Task                                                                                                                                                                                                                                | Files                                                                                                                       | Verify                        |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| T14.9.1 Service lists in make targets and workflows: `php database redis mailer kafka`                                                                                                                                              | `Makefile`, `.github/workflows/{tests,E2Etests,infection,load-tests,memory-tests,cache-performance-tests,schemathesis}.yml` | CI green                      |
| T14.9.2 Valkey image in compose (`REDIS_URL` unchanged)                                                                                                                                                                             | `docker-compose.yml`                                                                                                        | cache and lockout tests green |
| T14.9.3 `no-legacy-store-check` extended to MongoDB, LocalStack, SQS over compose, workflows, `.env*` and the production Dockerfile stages, skipping only LT-5 (stage `legacy_migration`) and LT-6 (`docker-compose.rehearsal.yml`) | `Makefile`                                                                                                                  | fails on fixtures             |
| T14.9.4 Full `make ci` on PG 19 recorded                                                                                                                                                                                            | PR                                                                                                                          | green                         |

AC: Given CI, When it runs, Then all suites pass on PostgreSQL 19. Given a MongoDB reference in compose, When
CI runs, Then it fails.

### S14.10 Sealed application keys

Org: 1 day · P3 wave 4 · Depends on: S14.7, S1.9 (repo adds S36.36 for T14.10.5) · Human-only: yes (a maintainer seals) · Traces: FR-58, FR-73 (repo adds FR-89) · Repo req: US-FR-4, US-FR-14, US-FR-43

- **Task:** T14.10.1 Key inventory and sealing runbook (JWT pair, OAuth pair and encryption key, passphrase, 2FA key, `APP_SECRET`, SMTP)
  - Files: `docs/operational.md`
  - Verify: reviewed
- **Task:** T14.10.2 Fingerprint check: under A1-false, `KEY_FINGERPRINTS` must match the mounted keys or the process stops
  - Files: `src/Internal/HealthCheck/...KeyMaterialCheckSubscriber` plus boot check
  - Verify: unit test
- **Task:** T14.10.3 Two-pod validation test: token issued by kernel A validates on kernel B with the same key files
  - Files: `tests/Integration/Auth/TwoInstanceTokenValidationTest.php`
  - Verify: green
- **Task:** T14.10.4 Human step: sealing per environment
  - Files: `deploy/chart/sealed/{test,prod}/*.yaml`
  - Verify: maintainer record
- **Task:** T14.10.5 Rotation register (audit row US-P-17): owner, rotation interval and last-rotated date for the JWT pair, the OAuth pair, the OAuth encryption key, the passphrase, the 2FA key, `APP_SECRET`, the SMTP credentials and the Valkey ACL password, in the register format of S36.36; signing and encryption keys change only in a planned, token-invalidating event with
  its own runbook entry (US-R5), never by the cadence check; the 2FA key also encrypts every user's TOTP secret and is not rotated without a re-encryption of those secrets, which is out of scope, while the mail payload key `MAIL_PAYLOAD_ENCRYPTION_KEY` of T14.2.3 is its own register row and rotates with its drain gate (the old key stays as `MAIL_PAYLOAD_ENCRYPTION_KEY_PREVIOUS`
  until no `mail_deliveries` row carries the old key id)
  - Files: `deploy/chart/rotation-register.yaml` (new), `docs/operational.md`
  - Verify: the S36.36 check fails on a secret without owner, interval or date and passes on this register
- **Task:** T14.10.6 Human step: rotation rehearsal in test for the SMTP credentials and the Valkey ACL password; pods pick up the sealed values through the rolling-restart harness of S7.12
  - Files: rehearsal record on #573, `docs/operational.md`
  - Verify: zero failed requests during the rotation

AC: Given sealed keys, When two pods validate a token issued by one, Then it validates. Given a regenerated
key under A1-false, When detected, Then the process stops. Given the register, When a secret has no owner,
interval or date, Then the S36.36 check fails. Given a rotation rehearsal of the SMTP credentials and the Valkey
ACL password under load, When it runs, Then no request fails.

### S14.11 A1-false dump, import and switch rehearsal

Org: 5 days · P3 wave 7 · Depends on: S33.12, S14.10 · Human-only: yes · Traces: FR-73 · Repo req: US-FR-15 · Conditional on A1-false

- **Task:** T14.11.1 Runbook: snapshot, freeze at the gateway route, in this order: (1) the freeze stops new requests; (2) the old release's web instances are stopped (scaled to zero) under their graceful shutdown (SIGTERM, which lets every request admitted before the freeze finish; the SIGTERM drain and grace period of US-NFR-3 apply) and zero running old web instances are
  observed, so no request can still write the store or enqueue a message such as a password reset `send-email`; a request that outlives the grace period is never treated as done: the runbook aborts the cutover and does not start the dump, the request timeout is only an alarm that triggers this abort, and on an abort the shared `messenger-consume` worker is restarted and
  confirmed to be consuming, the old web instances are restored, both are confirmed healthy, and only then is the freeze lifted, so no traffic is accepted while background processing is down and the old store stays authoritative; (3) only after step 2, the shared worker does the final drain of what those requests produced (`infrastructure/supervisor/supervisord.conf` runs one
  `messenger-consume` program that consumes `send-email`, `insert-user-batch` and `domain-events` together, so it may run during step 2 too, and its final stop comes after step 2 and after the final zero reads): `insert-user-batch`, `domain-events` and `send-email` each count zero, where a count is visible plus in-flight plus delayed messages (a failed attempt is re-queued with
  the retry delay of `config/packages/messenger.yaml`, and on SQS a delayed message is neither visible nor in flight, so the runbook also reads `ApproximateNumberOfMessagesDelayed`), zero on two consecutive reads at least 240 s apart because SQS counts are approximate (that wait counts toward the freeze time), and `failed-domain-events` is reviewed and empty; a buffered
  registration (`UserRegisteredBatchMessageHandler` is a batch handler and acknowledges a job only after `userRepository->save()`, when its batch is flushed) stays in flight until it is saved and acknowledged, so it is saved and acknowledged before the two zero reads can pass, not after the stop, and the runbook waits for the flush instead of assuming it; (4) the worker is then
  stopped from taking new work and stays stopped until the switch, and the runbook waits until it reports no in-flight job (every in-flight job has finished or been acknowledged, and a job that finishes can enqueue a delayed retry), then rechecks the visible, in-flight and delayed counts of the three queues once more: if any count is above zero, the worker is started again, the
  runbook returns to step 3 and repeats the two zero reads at least 240 s apart, and it stops the worker and rechecks again; (5) the gate holds when no old web instance is running and the post-stop recheck reads zero for the three counts, and the dump starts only then; the gate covers `domain-events` defensively (the event bus is the in-memory one today, so the transport is
  normally empty, but `DomainEventMessageHandler` would run
  store-writing `app.event_subscriber` subscribers for a queued message or after a later switch to the async bus; for example `UserConfirmedEventSubscriber` deletes a token, `EmailChangeRequestedEventSubscriber` replaces a request and `UserRegisteredEventSubscriber` saves a token); `send-email` does not write the user store but shares the worker, so it also reaches 0 before the
  dump, and a backlog that does not clear is covered by the 15-minute freeze alarm and the rollback; `notification-events` does not write the user store, so it holds only the switch: drain it to 0 (the old worker keeps consuming it; its pending and delayed entries) and review `failed-send-email` and `failed-notification-events` before the switch (review DLQs), import Job,
  dual-read, replay outbox, switch, post-switch checks (dual-read re-run and smoke on PostgreSQL), lift
  freeze (the point of no return, T14.11.3); before the freeze the runbook announces to OAuth client owners that user-bound OAuth tokens are not carried over and
  OAuth users sign in once after the switch (`US-ADR-14`), and e-mails every user listed under category (b) of the T33.11.2 exclusion report (excluded by the maintainer decision) that their account is not carried over and how to register again or contact support (`US-ADR-14`)
  - Files: `docs/data-migration-runbook.md`
  - Verify: reviewed
- **Task:** T14.11.2 Timed rehearsal on a restored snapshot copy in test with a stopwatch log
  - Files: rehearsal record on #573
  - Verify: freeze 15 minutes or less; the order is checked: the old web instances are at zero before the final worker drain and the worker stops only after the final zero reads; a request admitted before the freeze that enqueues a message (a password reset `send-email`) has that message sent before the worker stops; a registration batch smaller than the batch size, queued
    before the freeze, is saved and acknowledged before the two zero reads (its in-flight count holds the reads above zero until then) and the dump waits for that acknowledgement; after the worker stops and its in-flight jobs finish, the post-stop recheck of the three counts reads zero before the dump, and a delayed retry enqueued by a finishing job (planted in the rehearsal)
    makes the recheck non-zero, so the worker is started again, the drain resumes and the two reads at least 240 s apart are repeated; the visible, in-flight and delayed counts of `insert-user-batch`, `domain-events` and `send-email` are zero on two reads at least 240 s apart, with a failed `send-email` attempt waiting out its retry delay before the dump, and
    `failed-domain-events` is empty, before the dump; a write
    request started just before the freeze (for example a slow profile update) completes during the graceful shutdown and is in the snapshot, the dump does not start while any old web instance is running, and a request that exceeds the grace period aborts the cutover, after which the shared worker is consuming again and the old web instances are healthy before the freeze is lifted;
    the rehearsal record gives a time budget per step (freeze, web shutdown, final drain including the two reads, dump, import, dual-read, replay, switch, post-switch checks) so an overrun shows its step
- **Task:** T14.11.3 Rollback path and its window: while the freeze is held no live application write reaches PostgreSQL (only the migration writes, the import and the outbox replay, which copy the old store), so routing back to the unchanged MongoDB store (which stays authoritative) loses nothing once the shared `messenger-consume` worker is restarted and confirmed consuming
  and the old web instances are scaled back up and healthy, in that order, before the route goes back or the freeze is lifted; lifting the freeze is the point of no
  return, recorded on #572 after the
  post-switch checks, because PostgreSQL then accepts live application writes that MongoDB does not have and a route back
  would drop them. After the lift there is no rollback to MongoDB: recovery is forward only (fix, or a PostgreSQL point-in-time restore from the R2 backups, after a CloudNativePG on-demand backup at the freeze and another once the import verify passes), and the runbook says so. The old store stays snapshotted until a human tears it down (US-NFR-12)
  - Files: runbook
  - Verify: the rollback before the lift is exercised in the rehearsal (T14.11.2) and the runbook states the point of no return and the forward-only recovery after it
- **Task:** T14.11.4 Follow-up, does not block closing S14.11: run only after the production switch (after S14.13 and the exposure ladder at 100 percent) is recorded on #572, or after the decommission is recorded when A1 is true; delete the legacy tooling LT-1 to LT-9 (including the `legacy-migration-tests` target and the `tests/Integration/Migration` exclusion of
  `phpunit.xml.dist`) and their allow-list entries (`no-odm-check`, `no-legacy-store-check`); remove the **[protected]** `MongoDB` layer of `deptrac.yaml` requested in T33.11.1 (through the label); both gates then run without exceptions (`US-ADR-14`)
  - Files: `src/User/Infrastructure/{Adapter,Command}/*Legacy*`, `config/services_legacy.yaml`, `Dockerfile`, `composer.json`, `docker-compose.rehearsal.yml`, `Makefile`, `deploy/chart/templates/job-import.yaml`, `docs/data-migration-runbook.md`, `deptrac.yaml`, `phpunit.xml.dist`
  - Verify: `make ci` green; planted reference fails the gates; `make deptrac` green

AC: Given a restored snapshot copy, When the rehearsal runs, Then counts and checksums match and the freeze
is recorded. Given a freeze over 15 minutes, When measured, Then the route is rolled back and the plan is
revised. Given a message left on `send-email` or `notification-events`, or an unreviewed failure queue, When the switch is checked, Then the switch does not happen. Given a message still visible, in flight or delayed on `insert-user-batch`, `domain-events` or `send-email`, a registration job still in flight or an unacknowledged job, a non-empty or unreviewed
`failed-domain-events`, or only one zero read, or two zero reads less than 240 s apart, When the drain gate is checked, Then the dump does not start, and Given a count above zero on the recheck after the worker stopped, When the gate is checked, Then the worker is started again, the drain resumes, the two zero reads are repeated and the dump starts only when the recheck reads
zero. Given a request admitted before the freeze that enqueues a message after the freeze, When the gate runs, Then the old web instances are stopped and observed at zero first, and the worker does its final drain and stops only after that. Given an old web instance still
running because a write request admitted before the freeze is still in flight, When the drain gate is checked, Then the dump does not start, and Given that request outlives the grace period, When the gate is checked, Then the cutover is aborted, the shared worker is restarted and consuming, the old web instances are restored and healthy, and only then is the freeze lifted; and
Given the freeze is held, When the consumer has emptied the queues, Then it is stopped only after that and the gate holds on the zero counts. Given a partial registration batch buffered when the consumer stops taking new work, When the rehearsal runs, Then its jobs are saved and acknowledged and both counts reach zero before the dump; otherwise the runbook is revised. Given a
rollback
requested after the freeze is lifted, When the runbook is
followed, Then it refuses a route back to MongoDB and prescribes the forward recovery. Given the production switch recorded on #572 (after S14.13), When T14.11.4 runs, Then
the legacy tooling LT-1 to LT-9 is deleted and
the MongoDB gates run without exceptions.

### S14.12 Exposure ladder rehearsal

Org: 2 days · P3 wave 7 (the org table now places it there; it was wave 4) · Depends on: S14.6, S9.10, S16.11, S14.14, S14.16, S14.17, S14.18, S36.44 (the org also lists the cross-repository stories S19.8a and S16.14 to S16.17) · Human-only: no · Traces: FR-75 · Repo req: US-FR-16, US-FR-44

| Task                                                                                                                                                                                                                                                         | Files                                                                       | Verify                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------- | ------------------------------------------- |
| T14.12.1 Flag `user-service.k8s-exposure` with QA cohort rule and scheduled steps 1, 5, 25, 50, 100, default off                                                                                                                                             | `deploy/flags/test.yaml`, `prod.yaml`                                       | `make flags-lint`                           |
| T14.12.2 Rehearsal checklist and evidence capture (flag at QA, 0, 100; callers crm and website evaluate)                                                                                                                                                     | `docs/operational.md`                                                       | record attached to #573                     |
| T14.12.3 `flags-lint` fails a step above 5 percent when the availability and recovery record of S36.44 is not signed (assumption A5: the record location and format are fixed by S36.44; if the platform ships `flags-lint`, T14.6.3 becomes a thin wrapper) | `scripts/flags_lint.py`, `deploy/flags/test.yaml`, `deploy/flags/prod.yaml` | fixtures with and without the signed record |
| T14.12.4 The rehearsal checklist names the gates that must be green before a step above 5 percent: `deploy/verify`, `deploy/test-e2e`, the signed record and the reviewer approval of T14.7.10                                                               | `docs/operational.md`                                                       | record attached to #573                     |

AC: Given the flag at QA, When callers evaluate, Then only the QA cohort calls the route. Given the flag set
to 0, When callers evaluate, Then the route is disabled for them. Given a flag step above 5 percent and no signed
availability record (S36.44), When `flags-lint` runs, Then it fails.

### S14.13 Dark promotion, budgets and egress tests

Org: 3 days · P3 wave 8 · Depends on: S14.8, S14.9, S14.12, S4.9, S14.14, S14.15, S14.16, S14.17, S14.18, S36.44 (the org also lists S16.14 to S16.17) · Human-only: yes (the protected-configuration and ECR-retirement tasks go to a maintainer under the approval label) · Traces: NFR-21, FR-75 · Repo req: US-FR-17, US-FR-44 (contributes to US-FR-11)

- **Task:** T14.13.1 k6 scenarios against the cluster with PG (reuse `tests/Load/**` scenarios) and soak
  - Files: `tests/Load/**`, `Makefile` `load-tests`, `memory-load-soak-tests`
  - Verify: within budget
- **Task:** T14.13.2 p95 budget alert values after P2 capacity data
  - Files: `deploy/chart/values-prod.yaml` (`PrometheusRule`)
  - Verify: helm-unittest
- **Task:** T14.13.3 Positive egress tests under enforced NetworkPolicy: Pooler (runtime), the `-rw` service (migrate Job), Valkey, Kafka, SMTP 587 from the two message workers and the relay pod (the `vilna.io/egress=external` label is on the web pods, `worker-registrations`, `worker-events` and `worker-outbox`, and only the three workers mount the SES SMTP SealedSecret), the
  avatar object store endpoint (the S3 host of `S3ClientFactory`, Cloudflare R2 on the target platform, US-NFR-7),
  OAuth provider hosts, relay
  - Files: `scripts/egress_tests.py` (new), `Makefile` `egress-test`
    - Verify: 587 reachable from the two message workers and the relay pod, the other destinations reachable, and a probe to an RFC1918 address and one to a link-local address both denied
- **Task:** T14.13.4 **[protected]** retire ECR publishing after the first GHCR publish: `.github/workflows/publish-poc-images.yml`, `scripts/poc_image_publisher.py`, `scripts/poc_release_manifest.py`, `.github/deploy.md`, `docs/poc-image-publishing.md`, `make test-poc-publisher` and its Bats tests
  - Files: listed files
  - Verify: `no-aws-check` clean for workflows
- **Task:** T14.13.5 Dark promotion record: QA cohort works, others see nothing
  - Files: record on #573
  - Verify: recorded
- **Task:** T14.13.6 Availability and recovery rows for the record of S36.44 (audit row US-P-11): measured restore time of the `users` database from the pgBackRest backups in Cloudflare R2 restored on the rehearsal node (S2.8) and from the locked copy (S36.14), outbox replay time (the `app:replay-outbox` command of T14.3.3, within `OUTBOX_PUBLISHED_RETENTION_DAYS`) after a 15
  minute broker loss, sealed-key availability after a node rebuild (S1.13); beside them
  today's values (two DocumentDB instances across
  zones, seven-day snapshots, a cache replica) and the new three-node HA cluster with the rehearsal node as the site-loss standby (P-D7 settled in favour of HA); the owner signs
  - Files: `docs/operational.md` (table), record on #573
  - Verify: S36.44 review: every row shows legacy and new values
- **Task:** T14.13.7 Dark-promotion checklist: `deploy/verify` and `deploy/test-e2e` green on the commit, the record signed, the reviewer approved, the QA cohort checked; each item linked on #573
  - Files: `docs/operational.md`, record on #573
  - Verify: an attempt with a red `deploy/verify` is refused (org S8.5)

AC: Given prod, When promoted dark, Then the QA cohort works and others see nothing. Given memory above
budget, When the soak ends, Then promotion is blocked. Given the first GHCR publish, When the ECR publisher is
retired, Then a maintainer removes `publish-poc-images.yml` and its scripts and `no-aws-check` is clean for
workflows. Given the post-deploy gate of S14.14 red or the availability record unsigned, When dark promotion is
attempted, Then it is blocked.

### S14.14 Post-deploy gate for user-service

Org: 3 days · P3 wave 5 · Depends on: S14.8, S36.2 (repo adds S36.3 as the consumer of T14.14.1 and S36.4, S36.6 for T14.14.7) · Human-only: no · Traces: FR-81, FR-92 · Repo req: US-FR-36, US-FR-37, US-NFR-15

Org story: the Behat smoke suite (login, registration, OAuth token, password reset), Schemathesis and the k6 smoke run against the deployed service in test as the verify Job. The repository part is below. It closes audit rows US-P-4 (with T14.7.9) and US-P-5.

- **Task:** T14.14.1 Select and write the deployed smoke scenarios as a separate Behat suite `deployed-smoke`. The existing contexts drive the Symfony kernel in process and prepare data in the database, so they cannot run against pods (F18); the new suite uses an HTTP-only context. Scenarios: registration of a fresh synthetic account (201), sign-in (200 with tokens), `GET` of
  the own user, refresh-token rotation, OAuth token with the seeded client (`app:seed-test-oauth-client`, confirm it is idempotent and reads a fixed id and secret from the environment, else adapt it), two-factor setup, confirm and challenge, password-reset request (204), sign-out, `GET /healthz`, `GET /api/health`, one GraphQL query. Accounts are named `smoke-<run
id>@smoke.invalid`
  - Files: `behat.yml.dist` (suite `deployed-smoke`), `tests/Behat/DeployedSmokeContext/HttpSmokeContext.php` (new directory, acknowledged in the PR), `features/deployed_smoke/*.feature` (new, tag `@deployed-smoke`), `Makefile` `smoke-deployed` (new, reads `SMOKE_BASE_URL`)
  - Verify: `make smoke-deployed` green against the `frankenphp_prod` stack of `docker-compose.prod.yml` in CI and against k3d in `tilt ci`
- **Task:** T14.14.2 Package the suite as the verify image and declare the Jobs: stage `smoke_runner` (non-root, read-only root, test dependencies only, never the runtime image), k6 and Schemathesis images pinned by digest (`SCHEMATHESIS_IMAGE` of the `Makefile` already exists); `publish.yml` builds and signs the `smoke_runner` image from the same SHA (assumption A4: the shared
  workflow can publish a second image)
  - Files: `Dockerfile` (stage `smoke_runner`), `deploy/chart/values.yaml` and `values-test.yaml` (`verify.jobs`: `smoke`, `schemathesis`, `k6`), `.github/workflows/publish.yml`
  - Verify: image test (uid, read-only root, no `.env*`), `make image-scan`, helm-unittest renders three Jobs
- **Task:** T14.14.3 Cleanup: an `AfterScenario` hook deletes each synthetic account through its own token; a failed cleanup fails the Job and prints the ids; the suite never changes a flag, never touches the QA cohort of `user-service.k8s-exposure` and never uses an account it did not create
  - Files: `tests/Behat/DeployedSmokeContext/HttpSmokeContext.php`
  - Verify: unit test of the hook; test run leaves zero `smoke-*` accounts
- **Task:** T14.14.4 k6 smoke with its budget: the scenarios `health`, `signin`, `getUser`, `refreshToken`, `oauth` of `tests/Load/scripts/rest-api` against the test route (`createUser` is left out of the deployed list: it registers random accounts and keeps no identity, so it cannot be cleaned up; the runner registers its own `smoke-` accounts, see T14.14.10, and the
  registration load stays in the compose `make load-tests` of `load-tests.yml`), with the `smoke` thresholds of `tests/Load/config.json.dist` times a documented factor for the cluster, at most 2; a p95 or error-rate breach exits non-zero
  - Files: `tests/Load/config.deployed.json.dist` (new), `Makefile` `smoke-load-tests-deployed` (new; no compose start, it calls the deployed runner of T14.14.10 with `LOAD_TEST_CONFIG_FILE`)
  - Verify: seeded 500 ms delay fails the target; green run on k3d
- **Task:** T14.14.5 Schemathesis against the deployed contract: safe operations and negative inputs only, every case against the synthetic accounts; the stateful run stays in `make schemathesis-validate`, which is part of `make ci`
  - Files: `Makefile` `schemathesis-deployed` (new), `scripts/schemathesis-deployed.sh` (new)
  - Verify: seeded contract break (a removed field) fails it
- **Task:** T14.14.6 Chart wiring of the pre-promotion analysis: AnalysisTemplate metrics `smoke`, `schemathesis`, `k6`, deadline 15 minutes (a late Job is a failure), `verify.required: true` so that a render without Jobs fails
  - Files: `deploy/chart/values.yaml`, `deploy/chart/values.schema.json`, `deploy/chart/tests/verify_test.yaml`
  - Verify: helm-unittest: missing Job fails the render; k3d run with a seeded fault gives `deploy/verify` failure
- **Task:** T14.14.7 Prod layer: a read-only post-sync smoke (`GET` only: `/healthz`, `/api/health`, the OpenAPI document, one marker string) as a canary analysis step beside the one-per-minute probes of S9.8; failure aborts the canary and rolls back. Authenticated flows are not run in prod (accepted residual, see section 7)
  - Files: `features/deployed_smoke/readonly/*.feature` (tag `@deployed-smoke-readonly`), `Makefile` `smoke-deployed-readonly` (new), `deploy/chart/values-prod.yaml` (`analysis.postSync`, probe list)
  - Verify: template rejects a write call; k3d run with a broken marker aborts and rolls back
- **Task:** T14.14.8 Nightly lane against TEST: the full `deployed-smoke` suite, `schemathesis-deployed` and the k6 average profile; one issue opened or updated on red. The existing `load-tests.yml` cron (`make load-tests` on compose) is not touched
  - Files: `.github/workflows/nightly-deployed.yml` (new), `Makefile` `average-load-tests-deployed` (new)
  - Verify: scheduled run with a seeded failure opens one issue; the next red run updates it
- **Task:** T14.14.9 Binding-lane check: a script lists every lane of the test-gate map and fails if one disappears or is loosened (`ci` keeps its sub-targets, `ci-release` runs `ci` and the diff check, `load-tests.yml` keeps `schedule` and `make smoke-load-tests`, `E2Etests.yml` keeps `make behat`, `.github/required-pr-checks.txt` keeps its entries); added to
  `ci-static-analysis`
  - Files: `scripts/check_gate_lanes.sh` (new), `Makefile` `check-gate-lanes` (new), `tests/CLI/bats/make_gate_lanes_tests.bats` (new)
  - Verify: fixture that drops `make behat` from a workflow fails the check

- **Task:** T14.14.10 Deployed k6 runner: `tests/Load/run-smoke-load-tests.sh` runs every discovered scenario and `tests/Load/execute-load-test.sh` needs `docker compose exec` and the JWT private key (`generate-service-token.sh`), none of which exist in the compose-free verify Job, so a new `tests/Load/run-deployed-load-tests.sh` takes an explicit scenario list (default the
  five of T14.14.4) and never calls `docker`. Scheme: `tests/Load/utils/utils.js` builds `this.baseUrl` with a hardcoded `http://` from `API_HOST` and `API_PORT`, so it gains a variable `API_SCHEME` (default `http`, local runs unchanged) and builds `${scheme}://${host}:${port}/api`; the runner sets `API_SCHEME`, `API_HOST` and `API_PORT` from the Job environment (chart values
  `verify.k6.scheme`, `host`, `port`; `https` for the test route). Fixtures and credentials are explicit: the runner registers its synthetic `smoke-` accounts through the public API and signs them in, and deletes them at the end like T14.14.3 (the `createUser` scenario is not run). The scenarios `signin`, `getUser` and `refreshToken` read a users file (`/loadTests/` plus
  `usersFileName`, `users.json` in `tests/Load/config.json.dist`), which `execute-load-test.sh` normally fills for every scenario that `scenario_requires_seeded_users` accepts (`prepareUsers.js` registers the users with the service token, then `app:load-test:attach-access-tokens` writes JWT access tokens into the file through `docker compose exec`, which needs the signing key);
  the deployed runner runs neither, and writes that file itself from its own `smoke-` accounts and the tokens it got by signing them in, so no account outside its own exists; `oauth.js` rotates through a pool of 20 client ids (`oauthClientPoolSize`, suffixes `-1` to
  `-19`), so it reads the pool size from `OAUTH_CLIENT_POOL_SIZE` (default 20, local runs unchanged) and the runner sets it to 1 with the one dedicated test OAuth client whose id and secret come from a sealed Secret of the verify Job (no signing key in the `smoke_runner` image); a missing or rejected credential fails the Job with a message that names it
  - Files: `tests/Load/run-deployed-load-tests.sh` (new), `tests/Load/utils/utils.js`, `tests/Load/scripts/rest-api/oauth.js`, `tests/Load/config.deployed.json.dist`, `deploy/chart/values-test.yaml` (the Secret reference and `verify.k6`), `tests/CLI/bats/deployed_load_runner_tests.bats` (new)
  - Verify: bats: a scenario outside the list is not run, no `docker` call, `API_SCHEME=https` produces an `https://` base URL and the default stays `http://`, a pool size of 1 uses one client, a missing credential exits non-zero; green run on k3d that leaves zero `smoke-` accounts

AC: Given a broken token endpoint in test, When the verify Jobs run, Then `deploy/verify` is failure and the release stops. Given the smoke suite, When it runs, Then it changes only its own accounts and removes them. Given the verify Job, When the k6 smoke starts, Then only the named scenarios run, over the configured scheme, with no `docker` call and a single OAuth client,
using the fixtures and credentials it created or was given, a missing credential fails the Job, and no account is left behind. Given a k6 smoke run whose p95 or error rate breaches its budget, When the verify Jobs end, Then `deploy/verify` is failure. Given a chart with no verify Job
declared, When `promote.yml` runs, Then `deploy/verify` is failure. Given a prod sync whose read-only smoke fails, When the canary runs, Then it aborts and the Rollout rolls back. Given a change that removes a full lane (for example `make behat` from `E2Etests.yml`), When `make ci` runs, Then `check-gate-lanes` fails.

### S14.15 Operability pack for user-service

Org: 3 days · P3 wave 4 · Depends on: S14.4, S36.19, S36.11 · Human-only: no · Traces: FR-92, FR-85 · Repo req: US-FR-39, US-NFR-18

Org story: a user-service dashboard, alerts for login failure and token latency, and a runbook, so that operators keep the views and alarms of today (audit rows US-P-27, US-P-28, US-P-29, US-P-41).

- **Task:** T14.15.1 Alerts as `PrometheusRule` values: sign-in failure ratio, token endpoint p95 above the S14.13 budget, 5xx ratio, outbox oldest row age, Kafka consumer lag, mail-delivery backlog (claims older than the lease; also `user_service_mail_delivery_oldest_due_age_seconds` above a threshold well below the token lifetime and any increase of
  `user_service_mail_deliveries_purged_total`, the gauge `user_service_mail_deliveries_failed_unacknowledged{reason}` above 0 (`severity: ticket` for `permanent_rejection` and `message_rejected`, a page for `max_attempts`, `lease_expired` and `rcpt_breaker_exhausted`), cleared by `app:acknowledge-mail-failures` (`--event-id` for every role of an event, `--message-role` with
  `--event-id` for the rows of
  one role, `--requeue` to put `rcpt_breaker_exhausted` rows back to `pending`) as the runbook
  `docs/operational.md` describes, and any increase of
  `user_service_mail_relay_errors_total`; the counter `user_service_mail_deliveries_failed_total` is not alerted), worker heartbeat stale, readiness failing on
  key material. Each rule has a `severity` and a `runbook_url` that points to an anchor of
  `docs/operational.md`
  - Files: `deploy/chart/values.yaml` (`alerts`), `deploy/chart/tests/rules/*.test.yaml`, `Makefile` `alert-test` (new)
  - Verify: rule unit tests; a rule without `runbook_url` fails `chart-lint`
- **Task:** T14.15.2 Dashboard values for the one Perses dashboard of S36.19: request rate, errors, p95, sign-in outcomes, lockouts, outbox lag, consumer lag, mail backlog, PgBouncer pool saturation, worker restarts, canary state. Kept as code in git (P-D5)
  - Files: `deploy/chart/values.yaml` (`dashboard.panels`), `deploy/chart/tests/dashboard_test.yaml`
  - Verify: helm-unittest: dashboard object renders; every metric name exists in `/metrics` (T14.4.2, T14.4.10)
- **Task:** T14.15.3 Incident runbook: login failures, lockout storms, mail backlog, failed mail deliveries (the `user_service_mail_deliveries_failed_unacknowledged{reason}` alert, a ticket for `permanent_rejection` and `message_rejected` and a page for `max_attempts`, `lease_expired` and `rcpt_breaker_exhausted`: inspect the failed rows, then clear them with
  `app:acknowledge-mail-failures` (`--requeue` for `rcpt_breaker_exhausted` once the relay-wide cause is fixed, a plain acknowledgement otherwise; those rows are handled first in a mail payload key rotation, because a token-free one blocks its drain until it is acknowledged or requeued, and a requeue is refused once the purge has cleared the payload), optionally
  `--event-id` for every role of an event, narrowed to one role with `--message-role`, which requires `--event-id`), outbox lag, dead-letter replay (S14.17), key mismatch (S14.10), Valkey loss (S14.16), red post-deploy
  gate, rollback. Replaces the stale "Release SLOs And Alerts" text, which points at a central log dashboard this repository does not own
  - Files: `docs/operational.md`
  - Verify: docs check: every `runbook_url` anchor exists
- **Task:** T14.15.4 Availability SLO for `POST /api/signin` and `POST /api/users` (target OQ-9) with multi-window burn-rate rules (fast 1 h and 5 min, slow 6 h and 30 min) over the recording rules of S7.4; target and error budget written in the runbook
  - Files: `deploy/chart/values.yaml` (`alerts.slo`), `docs/operational.md`
  - Verify: rule unit tests with a synthetic error burst
- **Task:** T14.15.5 Routing test over every alert rule of this chart, not one severity: the platform rule is that a runtime alert fires a Slack message and a GitHub issue (org S36.17: "a runtime alert, When it fires, Then a Slack message and a GitHub issue both exist"; S9.4), so a chart test renders all rules of `alerts`, checks that each has a `severity` and a `runbook_url`
  that the routing tree of the platform matches, and the stub-webhook run fires one alert of each severity found and sees one message and one issue per alert; Slack down still opens the issue. No pager is added (P-D4)
  - Files: evidence record on #573 and the platform stub-webhook test run with this chart's rules
  - Verify: a rule with a `severity` that no route matches fails the chart test; stub webhook receives one message and one issue for each severity present, and the issue alone when Slack is down

AC: Given the service, When the chart renders, Then its dashboard and alert rules exist. Given a rule without a runbook link, When CI runs, Then it fails. Given a burn rate above the fast-window threshold, When the rule runs, Then a severity-1 alert fires, reaches Slack and opens a GitHub issue. Given any alert rule of the chart, When the routing test runs, Then it reaches
Slack and opens a GitHub issue, and a rule that no route matches fails the test.

### S14.16 Valkey lockout behaviour when the cache is lost

Org: 1 day · P3 wave 1 · Depends on: S5.5, S36.42 · Human-only: no · Traces: FR-92 · Repo req: US-FR-40

Org story: a defined behaviour when Valkey is down (lockout state fails closed for sign-in and the counters restart empty), so that a cache loss is not a bypass (audit row US-P-14). The repository also consumes the Valkey TLS and AUTH of S36.42.

- **Task:** T14.16.1 Observe, then define (F20). Today `isLocked` and `recordFailure` of `RedisAccountLockoutProvider` let a connection error escape and only a `false` script result becomes `AccountLockoutStorageException`; observe the real response first. Decision (`US-ADR-18`): a connection error maps to `AccountLockoutStorageException`, sign-in and passkey sign-in answer 503
  with `Retry-After` and create no session; counters and locks restart empty after a loss and the table of Valkey-held state (lockout, OAuth state, token store, rate-limiter state, caches) lists what resets
  - Files: `src/User/Infrastructure/Provider/RedisAccountLockoutProvider.php`, `src/User/Infrastructure/Provider/Exception/AccountLockoutStorageException.php`, `src/User/Application/Validator/UserCredentialValidator.php`, `PasskeyAccountLockoutValidator.php`, `docs/security.md`
  - Verify: unit tests for the connection-error mapping; Behat scenario
- **Task:** T14.16.2 Scenarios: Valkey unreachable gives 503 with `Retry-After`, no session and no lockout bypass; after the keys are flushed, 19 failures do not lock and the 20th does (the counter restarted)
  - Files: `features/account_lockout.feature`, a Behat step in `tests/Behat/UserContext/SignInSecurityContext.php`
  - Verify: Behat green
- **Task:** T14.16.3 Client side of S36.42: `REDIS_URL` uses `rediss://` and an ACL user in test and prod, with a Sentinel-aware DSN in prod (a replica plus three Sentinels) and a single instance with a plain DSN in test (compose keeps plain Valkey); a wrong password fails readiness and a plain connection is refused
  - Files: `.env`, `config/packages/cache.yaml`, `config/services.yaml` (the `Redis` services), `deploy/chart/values.yaml` (Secret refs), `tests/Unit/Config/RedisDsnConfigTest.php` (new)
  - Verify: config test; k3d refusal test of S36.42

AC: Given Valkey down, When a sign-in is tried, Then the documented fail-closed answer is returned. Given Valkey back with empty counters, When sign-ins resume, Then the counters restart and no error is raised. Given a client without the password or a plain connection, When it connects, Then it is refused.

### S14.17 Messaging durability: redrive and dead-letter retention

Org: 3 days · P3 wave 6 · Depends on: S5.3, S14.3 · Human-only: no · Traces: FR-92 · Repo req: US-FR-41

Org story: a dead-letter topic with 14 days retention, a redrive command and a lag alert, so that the SQS dead-letter behaviour is kept (audit row US-P-15). The legacy queues kept the two failure queues for 1,209,600 seconds (`messaging.py` in the legacy infrastructure repository).

- **Task:** T14.17.1 Topic settings: every `.dlq` topic declared in T14.3.5 (`user.events.v1.dlq`, `user.registrations.v1.dlq`, `user.notifications.v1.dlq`; there is no `user.mail.v1`) gets `retention.ms` of at least 1,209,600,000 (14 days); a DLQ record carries `x-error-class`, a scrubbed `x-error-message` and `x-attempts`
  - Files: `deploy/chart/values.yaml` (`kafka.topics`), `config/packages/messenger.yaml`, `deploy/chart/tests/kafka_test.yaml`
  - Verify: helm-unittest asserts retention of at least 14 days on every `.dlq` topic; integration test reads the headers
- **Task:** T14.17.2 Redrive command: `app:messenger:redrive --topic --limit --dry-run` republishes dead-lettered records to the source topic with the same `event_id` and `event_type`, so the consumer deduplicates by the pair (processed once); records restored from a volume snapshot (S29.7) are deduplicated the same way
  - Files: `src/Shared/Infrastructure/Command/RedriveDeadLetterCommand.php` (new directory, acknowledged in the PR), `Makefile` `redrive-dlq` (new), `docs/operational.md`
  - Verify: integration test: redrive twice, one effect; replay of a snapshot copy, one effect
- **Task:** T14.17.3 Lag and dead-letter rules: consumer lag above the limit for 10 minutes, any record in a DLQ for 15 minutes, outbox backlog age above the limit (shared with T14.15.1)
  - Files: `deploy/chart/values.yaml` (`alerts`), `deploy/chart/tests/rules/messaging.test.yaml`
  - Verify: rule unit tests

AC: Given a failing message, When retries end, Then it lands in the dead-letter topic with its error. Given a dead-lettered message, When the redrive runs, Then it is processed once. Given consumer lag above the limit, When the rule runs, Then an alert fires. Given a DLQ topic, When the chart renders, Then its retention is at least 14 days.

### S14.18 Auth audit events

Org: 2 days · P3 wave 4 · Depends on: S14.4, S36.15 · Human-only: no · Traces: FR-84, FR-92 · Repo req: US-FR-42, US-NFR-17

Org story: sign-in, lockout, token and password-reset events written as audit lines and shipped to the audit archive, so that authentication is auditable for 400 days (audit row US-P-30).

- **Task:** T14.18.1 Event list: `auth.signin.success` (`UserSignedInEvent`), `auth.signin.failure` (`SignInFailedEvent`), `auth.lockout` (`AccountLockedOutEvent`), `auth.token.refresh` (`RefreshTokenRotatedEvent`), `auth.token.reuse` (`RefreshTokenTheftDetectedEvent`), `auth.2fa.failure` and `auth.2fa.success` (`TwoFactorFailedEvent`, `TwoFactorCompletedEvent`),
  `auth.2fa.enabled` and `auth.2fa.disabled`, `auth.recovery_code.used`, `auth.password.reset_requested` and `auth.password.reset_confirmed`, `auth.password.changed`, `auth.session.revoked` and `auth.session.revoked_all`
  - Files: `docs/security.md` (table: event name, domain event, fields)
  - Verify: reviewed
- **Task:** T14.18.2 Logger (`US-ADR-17`): `AuthAuditLogEventSubscriber` writes one line per event to the Monolog channel `auth_audit` with `audit_event`, `user_id` (for an unknown account the salted SHA-256 of the normalized e-mail, never the e-mail), `source_ip` (from the events: `SignInFailedEvent` already carries `ipAddress`; `AccountLockedOutEvent` and
  `RefreshTokenRotatedEvent` get it in T14.18.5), `session_id`, `outcome`, `event_id`, `event_type` and `trace_id`; fields come from an
  allow-list and never from `toArray()`; Vector routes the channel to the 400-day lane of S36.15
  - Files: `src/User/Application/EventSubscriber/AuthAuditLogEventSubscriber.php` (new), `config/packages/monolog.yaml` (channel `auth_audit`), `config/services.yaml` (tag), `tests/Unit/User/Application/EventSubscriber/AuthAuditLogEventSubscriberTest.php`
  - Verify: unit tests for every event type, including the three of T14.18.5; a duplicate delivery repeats the same `event_id`
- **Task:** T14.18.3 Redaction test: no password, token, recovery code, secret, authorization value or e-mail in any audit line; the existing `SensitiveDataRedactionProcessor` runs on the channel
  - Files: `tests/Unit/Shared/Infrastructure/Observability/Processor/` (extended), `features/auth_audit.feature` (new), a test log handler step
  - Verify: Behat: failed sign-in produces one line with user id and source address and no secret
- **Task:** T14.18.4 Record in the S14.2 handler inventory that the audit subscriber is best effort (a duplicate line is harmless) and that audit lines wait in the outbox and the topic while a consumer is down (alert: consumer lag)
  - Files: `docs/design-and-architecture.md` (the T14.2.1 table)
  - Verify: reviewed

- **Task:** T14.18.5 Supply the audit fields the events lack, additively (checked in `src/User/Domain/Event`): `AccountLockedOutEvent` carries only `email`, the counters and the duration, and `RefreshTokenRotatedEvent` carries only `sessionId` and `userId`, so both gain a `string $ipAddress` (empty string when unknown, optional in `fromPrimitives` so an older payload still
  loads); `SignInFailedEvent` carries `email` but no user id, so it gains a nullable `?string $userId` (null for an unknown account, where the subscriber logs the salted SHA-256 of the normalized e-mail and never the e-mail). `SignInEventFactory` and `RefreshTokenEventFactory` take the values from the places that already hold them: the client address and the resolved user at
  the sign-in and lockout call sites, the request context at the refresh call site. The allow-list and the redaction rule of T14.18.2 and T14.18.3 stay as they are
  - Files: `src/User/Domain/Event/{AccountLockedOutEvent,RefreshTokenRotatedEvent,SignInFailedEvent}.php`, `src/User/Domain/Factory/Event/{SignInEventFactory,RefreshTokenEventFactory}*.php`, the call sites of the factories, `tests/Unit/User/Domain/Event/**`, `tests/Unit/User/Domain/Factory/Event/**`
  - Verify: unit tests per event type: `source_ip` present on lockout and refresh, `user_id` present for a known account and the hash (never the e-mail) for an unknown one, `source_ip` read from the `X-Forwarded-For` that the gateway writes (trusted through `TRUSTED_PROXIES`, the pod CIDR) and never from one a caller supplies (the counted peer-address fallback of the gateway,
    shared by the clients that hit it, is an accepted residual), a full-chain test (edge, gateway, service) in
    which two distinct external addresses stay distinct in the audit `source_ip` and in the sign-in limiter keys and a client-supplied `X-Forwarded-For` changes neither, an old payload without the new fields still loads;
    `make unit-tests`, `make infection`

AC: Given a failed sign-in, When it happens, Then an audit line with the user id (or the hashed e-mail for an unknown account) and the source address exists in the log store. Given an audit line, When it is written, Then it holds no password, token or e-mail. Given a lockout or a token rotation, When the audit line is written, Then it carries the source address, and given a
failed sign-in for a known or an unknown account, When the audit line is written, Then it carries the user id or the salted hash. Given a day end, When the archive shipper runs (S36.15), Then the lines are in the 400-day bucket.

## Section 4. Wave order and critical path for this repository

| Phase and wave | Stories                                                   |
| -------------- | --------------------------------------------------------- |
| P0 wave 1      | S21.1                                                     |
| P0 wave 2      | S21.2, S21.3, S28.2                                       |
| P0 wave 4      | S21.5                                                     |
| P3 wave 1      | S33.1, S14.16                                             |
| P3 wave 2      | S33.2, S14.1                                              |
| P3 wave 3      | S33.3, S14.4, S14.6, S14.7                                |
| P3 wave 4      | S33.4, S33.6, S33.7, S14.2, S14.8, S14.10, S14.15, S14.18 |
| P3 wave 5      | S33.5, S33.8, S33.9, S33.11, S14.3, S14.14                |
| P3 wave 6      | S33.10, S33.12, S14.5, S14.17                             |
| P3 wave 7      | S14.9, S14.11, S14.12                                     |
| P3 wave 8      | S14.13                                                    |

The table mirrors the current org P3 table, which already places S14.2 in wave 4, S14.3 in wave 5, S14.5 in
wave 6 and S14.12 in wave 7 (this bundle had S14.12 in wave 4 and S14.2 to S14.5 one wave earlier).

Critical path inside the repository: S33.1 (5) then S33.2 (3), S33.3 (5), S33.4 (5), S33.5 (5), S33.10 (3),
S14.9 (2), S14.13 (3) = 31 engineer-days. The org P3 critical path is 32 engineer-days because it ends with
the bootstrap-infrastructure exit review S0.11 (1 day); the user-service part of it is the same 31 days.
The parity stories add nothing to it at the org sizes: a second chain, S33.4 (day 18), S14.3 (day 23), S14.17
(day 26), S14.12 (day 28), S14.13 (day 31), ties with it, and S14.14 runs on days 16 to 19 after S14.8. S14.15,
S14.16 and S14.18 sit off both chains. If the repository-level overage of section 5 on S14.3, S14.17 or S14.13
is real, the second chain becomes the critical path.

Effective waves after the repo-level extra dependencies (S33.3 before S14.2, S33.4 before S14.3, S33.4 before
S33.6, S14.4 before S14.3, S33.7 before S14.3, S14.7 before the chart parts of S14.2, S33.7 and S33.12): the org table already holds the
shifts of S14.2, S14.3 and S14.5; only S33.6 moves from wave 4 to wave 5 (S14.7 is in wave 3 and ends before S14.2 starts in wave 4, so the new edge moves nothing; S33.7 is in wave 4 and S14.3 in wave 5, so the S33.7 edge moves nothing either; S14.2 gets no S33.7 edge, which would move it to wave 5, so T14.3.3 adds its mail purge entry). None is on the critical path (S14.5
ends on day 26 of 31).

Independence for `/sdlc-implement`: two stories are independent when neither appears in the other's
dependency closure (org plus repo-level edges). Within one wave this holds for every pair except S33.4 and
S33.6 (wave 4), which are dependent and run in order; the parity stories add no dependent pair (S14.14 and S14.3
in wave 5, S14.17 and S14.5 in wave 6, S14.12 with S14.9 and S14.11 in wave 7 are independent). Pull requests are still finished one at a time (repository rule), so independence only decides the
order in which work may start, not parallel pushes.

Human-only stories: S33.12, S14.10, S14.11, S14.13 (for its protected-config and ECR retirement tasks) and the
steps outside the repository that stop a release without a person: the owner's signature of S36.44 and the
reviewer approval of S36.41. The protected-config and ECR retirement tasks that go to a maintainer (T14.4.8, T14.5.5, T14.6.4, T14.13.4, T33.11.1, and the `deptrac.yaml` part of T14.11.4).

## Section 5. Estimate reconciliation (finding F5)

- **Item:** E33 total
  - Org value: 43 engineer-days in `epics.md`; "3 to 4 engineer-weeks" in strategy 5.4 and FR-65
  - Repo view: S33.1 to S33.10 alone sum to 35 days (7 weeks); S33.11 and S33.12 add 8 for the A1-false tooling. The strategy figure only fits if the tooling and the test rewrite are excluded
- **Item:** Test rewrite load
  - Org value: not itemised
  - Repo view: 102 files reference ODM or MongoDB at `7b81574` (command and categories in research section 6): 32 repository unit tests, 6 adapter unit files, 9 type unit tests, 11 command unit files (10 deleted with their commands, 1 ported), 10 other unit tests, 14 integration files, 13 Behat support files, 3 features, 1 Bats, 1 memory test case, 2 load scripts, with 100
    percent line coverage and MSI 100 required
- **Item:** Rebaseline at `7b81574`
  - Org value: story sizes unchanged
  - Repo view: main added passkeys, e-mail change and social unlink: 4 documents (15 in all), 4 repositories (11), 3 `User` fields, 7 guards, 1 TTL index, the notification Kafka relay and the S3 avatar client; 9 tasks added (175 in all), sizes not re-estimated. S21.6 must reconcile S33.1, S33.3, S33.4, S33.7, S33.8 and S14.3 with this surface
- **Item:** E14 total
  - Org value: 51 engineer-days in 18 stories (S14.1 to S14.13: 39; S14.14 to S14.18: 12)
  - Repo view: consistent with the 18 stories; S14.3 (5) and S14.11 (5) carry the largest uncertainty; the repository-level additions of the parity amendment are not in the org sizes (row "Parity amendment")
- **Item:** User-service total including slices
  - Org value: 107 engineer-days (51 + 43 + 11 + 2)
  - Repo view: S21.6 must confirm or correct E33 and decide scope or schedule if it grows beyond the 17 to 20 week plan
- **Item:** Parity amendment (not agreed with the org)
  - Org value: S14.14, S14.15, S14.16, S14.17 and S14.18 are sized at 3, 3, 1, 3 and 2 days; S14.7, S14.10 and S14.13 keep their org sizes
  - Repo view: the repository tasks T14.2.3 (the extra S14.2 scope), T14.3.9, T14.7.9 to T14.7.12, T14.10.5, T14.10.6, T14.13.6, T14.13.7 and the extra tasks of S14.14 to S14.16 and S14.18 are estimated at about 8 engineer-days above the org sizes (S14.2 +1 for the mail relay command, its stage-tagging transport and its payload key, S14.3 +0.5, S14.7 +1, S14.10 +0.5, S14.13
    +0.5, S14.14 +2, S14.15 +1, S14.16 +1, S14.18 +0.5). The planning number stays the org number. The overage is a
    reconciliation item for the org, and because the chain S14.3, S14.17, S14.12, S14.13 ties with the 31-day path, overage on it moves the critical path
- **Item:** Reconciliation record
  - Org value: org readiness IR-17 (MAJOR, accepted with condition)
  - Repo view: The org already records the same gap: S33.1 to S33.10 total 35 days against 15 to 20, accepted on the condition that S21.6 reconciles the sizes and S0.7 informs the product owner. This bundle adds no scope; 43 stays the planning number, 3 to 4 weeks stays the strategy figure until S21.6

## Section 6. Epic issue checklists (proposed text for the epic issues)

### VilnaCRM-Org/user-service#573 E14 Run user-service on Kubernetes

- [ ] S14.1 Production-ready image
- [ ] S14.2 Idempotent consumers (#531)
- [ ] S14.3 Kafka through the shared transport and `user.events.v1`
- [ ] S14.4 Prometheus metrics, health check and JSON logs
- [ ] S14.5 SMTP mail and AWS dependency removal
- [ ] S14.6 OpenFeature with GO Feature Flag
- [ ] S14.7 Chart, values, Tilt, route file and CORS
- [ ] S14.8 Workers and PreSync migrations
- [ ] S14.9 Behat and integration suites on PostgreSQL 19
- [ ] S14.10 Sealed application keys (human)
- [ ] S14.11 A1-false dump, import and switch rehearsal (human, conditional)
- [ ] S14.12 Exposure ladder rehearsal
- [ ] S14.13 Dark promotion, budgets and egress tests
- [ ] S14.14 Post-deploy gate for user-service
- [ ] S14.15 Operability pack for user-service
- [ ] S14.16 Valkey lockout behaviour when the cache is lost
- [ ] S14.17 Messaging durability: redrive and dead-letter retention
- [ ] S14.18 Auth audit events
- [ ] S28.2 PHP OpenFeature provider (slice, P0)

### VilnaCRM-Org/user-service#572 E33 Move user-service from Doctrine ODM to Doctrine ORM on PostgreSQL

- [ ] S33.1 Behaviour-pinning tests before the move
- [ ] S33.2 Schema design and conventions
- [ ] S33.3 Entities and expand-only migrations
- [ ] S33.4 Eleven repositories ported
- [ ] S33.5 League OAuth persistence adapters ported
- [ ] S33.6 Partial unique index on `normalizedEmail`
- [ ] S33.7 `PendingTwoFactor` TTL replacement
- [ ] S33.8 Compare-and-swap as `UPDATE ... WHERE version = ?` (guard form, F1)
- [ ] S33.9 No session state under the Pooler
- [ ] S33.10 ODM removal and green suites on PostgreSQL 19
- [ ] S33.11 Export tool and dual-read verifier
- [ ] S33.12 Data-migration rehearsal in test (human, conditional)
- [ ] S21.1 PostgreSQL 19 compose and CI slices for both PHP services (P0)
- [ ] S21.2 Partial unique index and TTL replacement (P0)
- [ ] S21.3 Compare-and-swap, OAuth adapters and custom types (P0)
- [ ] S21.5 ORM paginator and prepared statements behind PgBouncer (P0)

## Section 7. Parity trace: audit rows to stories, tasks and residuals

Source: the parity audit of user-service (42 rows: 15 better, 17 parity, 7 weaker, 3 gaps) against the AWS
infrastructure in `user-service-infrastructure`, the org decisions P-D1 to P-D10 and the org
`parity-matrix.md` (rows PM-5, PM-27, PM-73, PM-86, PM-93, PM-123, PM-137, PM-170, PM-173, PM-187,
PM-198, PM-242 and the parity rows of user-service). "Covered" means covered when the named story is
merged; an accepted residual stays open until the owner signs it in S0.13 and S36.44. A row with no
repository task is delivered by an org story that this repository only consumes.

| Audit row | Capability                                                                      | Audit verdict | Story and tasks                                                                                            | Residual or note                                                                                                                     |
| --------- | ------------------------------------------------------------------------------- | ------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| US-P-1    | PR gate: unit, integration, Behat, Infection, Psalm, PHPInsights, Deptrac, lint | parity        | S14.9 T14.9.1, T14.9.4; repeated on the merged SHA by T14.7.9                                              | none                                                                                                                                 |
| US-P-2    | OpenAPI and GraphQL diff, Schemathesis, spec commit                             | parity        | S14.1 AC, S14.9; T14.14.5 adds the deployed contract check                                                 | none                                                                                                                                 |
| US-P-3    | Memory, soak and cache-performance gates                                        | parity        | S14.9 T14.9.1 (now names `cache-performance-tests.yml`), S14.13 T14.13.1                                   | none                                                                                                                                 |
| US-P-4    | Publish precondition: `make ci` and `git diff --exit-code` on the SHA           | GAP           | S14.7 T14.7.9 (`ci-release`), T14.14.9 (lane check); org S36.1                                             | org S36.1 does not state the clean-tree check or the credential-free job; asked of the org (readiness section 6)                     |
| US-P-5    | Functional smoke on the running service before promotion                        | GAP           | S14.14 T14.14.1 to T14.14.10; org S36.2, S36.3, S36.4, S36.6                                               | none today either; now better than today                                                                                             |
| US-P-6    | Nightly full load test, PR smoke load test                                      | parity        | `load-tests.yml` unchanged (S14.9 T14.9.1); T14.14.8 adds the deployed nightly; S14.13 T14.13.1            | none                                                                                                                                 |
| US-P-7    | Release strategy                                                                | better        | S14.7 (Rollout canary)                                                                                     | none                                                                                                                                 |
| US-P-8    | Automatic rollback                                                              | better        | org S8.8; T14.14.7 adds rollback on a failed prod smoke                                                    | none                                                                                                                                 |
| US-P-9    | Health checks and graceful lifecycle                                            | better        | S14.1, S14.8                                                                                               | none                                                                                                                                 |
| US-P-10   | Autoscaling                                                                     | better        | S14.7 T14.7.2 (HPA)                                                                                        | none                                                                                                                                 |
| US-P-11   | Multi-AZ availability of compute and data                                       | weaker        | T14.13.6 (RTO and RPO rows), T14.12.3 (no flag step above 5 percent without the signed record); org S36.44 | residual: loss of the EU site is a restore onto the rehearsal node (P-D7 settled for HA); signed in S36.44 and S0.13 before any ramp |
| US-P-12   | Backups and point-in-time recovery                                              | better        | org S2.5, S2.8, S22.1 to S22.3 (R2 backups, weekly restore drill); T14.13.6 records the restore            | none                                                                                                                                 |
| US-P-13   | Protection of production data from accidental delete                            | parity        | T14.7.12 (no stateful object in the chart); org S36.27, S1.5                                               | none                                                                                                                                 |
| US-P-14   | Cache tier encryption, auth and failover                                        | weaker        | S14.16 T14.16.1 to T14.16.3; org S36.42, S5.5                                                              | residual: Sentinel failover, no snapshots for Valkey (state is rebuildable; T14.16.1)                                                |
| US-P-15   | Queue durability, redrive and 14-day dead-letter retention                      | weaker        | S14.17 T14.17.1 to T14.17.3; S14.3 T14.3.9                                                                 | residual: RF 3 and min ISR 2, no Kafka backup; the outbox keeps events and replays them                                              |
| US-P-16   | Transactional e-mail through SES                                                | parity        | S14.5, S14.2 (`mail_deliveries`)                                                                           | no bounce or complaint handling today or in the plan                                                                                 |
| US-P-17   | Secrets management and rotation                                                 | weaker        | S14.10 T14.10.5, T14.10.6; org S36.36                                                                      | residual: rotation is a rehearsed manual step with a cadence and an expiry alert, not the automatic `ROTATE` of the cache token      |
| US-P-18   | Workload IAM and OIDC least privilege                                           | better        | S14.5 (no AWS SDK in pods)                                                                                 | none                                                                                                                                 |
| US-P-19   | Network isolation                                                               | better        | S14.13 T14.13.3                                                                                            | none                                                                                                                                 |
| US-P-20   | TLS termination, redirect, invalid-header handling                              | parity        | org S36.9 at the edge; no repository task                                                                  | none                                                                                                                                 |
| US-P-21   | Web application firewall                                                        | parity        | org S36.7, S36.8 (P-D1): the edge WAF and rate limit now cover the api host; no repository task            | none today; now better                                                                                                               |
| US-P-22   | Registry: immutable tags, scan, lifecycle                                       | better        | S14.1 T14.1.7, S14.7                                                                                       | none                                                                                                                                 |
| US-P-23   | Policy as code                                                                  | better        | org S6.4 to S6.6, S36.26; owner and cost-center labels by org S36.39 through the library chart             | none                                                                                                                                 |
| US-P-24   | Infrastructure preview and destructive-diff gate                                | parity        | org S1.10, S1.5; no repository task                                                                        | none                                                                                                                                 |
| US-P-25   | Drift detection for the AWS layer                                               | GAP           | org S36.25 (nightly refresh for `pulumi/clusters`), S36.38 (Argo CD health); no repository task            | this repository owns no Pulumi program; covered when S36.25 is merged                                                                |
| US-P-26   | Metrics and business instrumentation                                            | parity        | S14.4 T14.4.2, T14.4.10                                                                                    | none                                                                                                                                 |
| US-P-27   | Alerting                                                                        | better        | S14.15 T14.15.1, T14.15.5; org S36.17 (Slack), S9.4 (issue)                                                | no pager: Slack and GitHub issue are the chosen channels (P-D4)                                                                      |
| US-P-28   | SLO and burn-rate alerts                                                        | parity        | S14.15 T14.15.4 (adds an availability SLO)                                                                 | none today; now better                                                                                                               |
| US-P-29   | Dashboards                                                                      | weaker        | S14.15 T14.15.2; org S36.18, S36.19 (Perses, P-D5)                                                         | none                                                                                                                                 |
| US-P-30   | Log retention, access and audit logs                                            | weaker        | S14.18 T14.18.1 to T14.18.5; org S36.15, S36.43, S36.10, S36.13                                            | residual: hot store keeps 3 days; older lines are searched through the archive runbook, not a live query (P-D3)                      |
| US-P-31   | Distributed tracing                                                             | parity        | S14.4 T14.4.5 (trace id on JSON lines)                                                                     | none                                                                                                                                 |
| US-P-32   | Synthetic and external checks                                                   | better        | org S9.8, S36.4; T14.14.7                                                                                  | none                                                                                                                                 |
| US-P-33   | Preview environments                                                            | parity        | none for this service (P-D2 covers crm and website); S14.7 T14.7.5 (Tilt) and T14.7.11 (k3d install)       | none                                                                                                                                 |
| US-P-34   | Cost management                                                                 | better        | org S30.4, S30.6, S36.39, S36.40; no repository task                                                       | none                                                                                                                                 |
| US-P-35   | Notifications and status reporting                                              | parity        | S14.7 T14.7.11 (rendered diff); org S36.28, S36.17                                                         | none                                                                                                                                 |
| US-P-36   | Human approval before production change                                         | weaker        | S14.7 T14.7.10; org S36.41                                                                                 | the owner decides the final set of services (OQ-10); until then user-service is gated                                                |
| US-P-37   | Evidence of what was released                                                   | better        | org S6.1 to S6.3, S8.2                                                                                     | none                                                                                                                                 |
| US-P-38   | Schema and data migration safety                                                | better        | S14.8, S14.11                                                                                              | none                                                                                                                                 |
| US-P-39   | Feature exposure control                                                        | better        | S14.12, S14.6                                                                                              | none                                                                                                                                 |
| US-P-40   | Worker isolation                                                                | parity        | S14.8                                                                                                      | none                                                                                                                                 |
| US-P-41   | Operational runbooks                                                            | parity        | S14.15 T14.15.3, S14.10 T14.10.1, S14.11 T14.11.1; org S36.34                                              | none                                                                                                                                 |
| US-P-42   | Infrastructure code quality gates                                               | parity        | S14.7 T14.7.7                                                                                              | none                                                                                                                                 |

Counts of this table: 42 rows, 15 better, 17 parity, 7 weaker (US-P-11, 14, 15, 17, 29, 30, 36) and 3 gaps
(US-P-4, 5, 25). Every weaker or gap row has a story, a task or an org story. Accepted residuals: US-P-11 (P-D7),
and the stated residuals of US-P-14, US-P-15, US-P-17 and US-P-30, which the owner signs with the availability
record (S36.44) and the parity matrix (S0.13).

Residual that is not an audit row: authenticated flows are not run in prod by the post-sync smoke (T14.14.7 is
read-only by org rule S36.4). They are proven on the merged SHA (T14.7.9), in TEST before promotion (S14.14), by the
dark promotion with the QA cohort (S14.13) and by the canary metrics. A synthetic sign-in probe in prod needs a
lockout exemption and is not planned.

Platform stories this repository consumes with no repository task: S36.1, S36.2, S36.3, S36.4, S36.6, S36.9,
S36.11, S36.15, S36.17, S36.18, S36.19, S36.25, S36.27, S36.28, S36.32, S36.36, S36.38, S36.41, S36.42,
S36.43, S36.44.

## Appendix A. Behaviour matrix pinned by S33.1

- **ID:** B1
  - Behaviour: duplicate e-mail on save raises `DuplicateEmailException`, case and whitespace insensitive
  - Source: `MongoDBUserRepository::save`
- **ID:** B2
  - Behaviour: `findByEmail` matches the stored e-mail exactly; `findByEmailCaseInsensitive` trims and lower-cases
  - Source: same
- **ID:** B3
  - Behaviour: `findByEmails` returns each match once for unique normalized candidates
  - Source: same
- **ID:** B4
  - Behaviour: batch save flushes per `USER_INSERT_BATCH_SIZE`; a duplicate in a batch raises the exception and the repository stays usable
  - Source: same
- **ID:** B5
  - Behaviour: `markAsRotatedIfActive`: true once; false when rotated, revoked or expired
  - Source: `MongoDBAuthRefreshTokenRepository`
- **ID:** B6
  - Behaviour: `markGraceUsedIfEligible`: true once inside the window; false outside, reused, revoked or expired
  - Source: same
- **ID:** B7
  - Behaviour: `revokeBySessionId` revokes only unrevoked tokens and managed objects are not stale afterwards
  - Source: same
- **ID:** B8
  - Behaviour: `revokeOtherActiveByUserId` skips the current session and returns the modified count
  - Source: `MongoDBAuthSessionRepository`
- **ID:** B9
  - Behaviour: `markAsUsedIfUnused` once; `countUnusedByUserId`; `deleteByUserId` returns the count
  - Source: `MongoDBRecoveryCodeRepository`
- **ID:** B10
  - Behaviour: `consumeIfActive`: single use; `expiresAt == now` is still active
  - Source: `MongoDBPendingTwoFactorRepository`
- **ID:** B11
  - Behaviour: reset token lookup by SHA-256 of the plain token; `findByUserID` newest first; `saveBatch`; `deleteAll`
  - Source: `MongoDBPasswordResetTokenRepository`
- **ID:** B12
  - Behaviour: social identity lookups; unique (provider, providerId) and (userId, provider)
  - Source: `MongoDBSocialIdentityRepository`
- **ID:** B13
  - Behaviour: access token persisted only when `persist_access_token`; `find` null otherwise; `clearExpired` unlinks refresh tokens and returns the count
  - Source: `AccessTokenManager`
- **ID:** B14
  - Behaviour: refresh token `clearExpired` count; a revoked token is rejected on reuse
  - Source: `RefreshTokenManager`
- **ID:** B15
  - Behaviour: authorization code save then refresh; `clearExpired`
  - Source: `AuthorizationCodeManager`
- **ID:** B16
  - Behaviour: client save dispatches `PreSaveClientEvent`; `list` is all-of on grants, redirect URIs, scopes; null filter lists all; `remove`
  - Source: `ClientManager`
- **ID:** B17
  - Behaviour: `CredentialsRevoker` by user and by client revokes access tokens, codes and refresh tokens; unknown client is a no-op
  - Source: `CredentialsRevoker`
- **ID:** B18
  - Behaviour: custom types round trip; null becomes empty list; non-array rejected; invalid UUID rejected; provider accepts string or value object
  - Source: `DoctrineType/*`
- **ID:** B19
  - Behaviour: removal of a client with tokens: observed behaviour of its tokens (to be observed, F6); the ORM keeps the observed outcome, no cascade (OQ-7 option A, F14)
  - Source: `ClientManager::remove`
- **ID:** B20
  - Behaviour: pending 2FA fields round trip including `failedAttempts` and `rememberMe`; default TTL 5 minutes
  - Source: `PendingTwoFactor`
- **ID:** B21
  - Behaviour: user fields round trip including nullable `twoFactorSecret` and 64-bit `lastAcceptedTotpTimestep`
  - Source: `User`
- **ID:** B22
  - Behaviour: timestamps round trip in UTC at millisecond precision
  - Source: all date fields
- **ID:** B23
  - Behaviour: lookup by a non-UUID user id returns "not found", not a server error (to be observed)
  - Source: `DomainUuidType`
- **ID:** B24
  - Behaviour: after bulk writes the next read returns fresh state
  - Source: repositories with `clear(Class)`
- **ID:** B25
  - Behaviour: identity map after guards: `markAsUsedIfUnused` updates an already-managed `RecoveryCode`; `markAsRotatedIfActive`, `markGraceUsedIfEligible` and `consumeIfActive` leave managed instances untouched
  - Source: `MongoDBRecoveryCodeRepository::syncManagedRecoveryCodeUsage`, refresh-token and pending-2FA repositories
- **ID:** B26
  - Behaviour: multi-row reads with no explicit sort (`AuthSession` and `RecoveryCode` `findByUserId`, refresh tokens by session, `ClientManager::list`, `findByEmails`): pinned as set equality; if a caller or API response depends on today's natural (insertion) order, S33.4 adds an explicit `ORDER BY` and the test pins that order
  - Source: the five readers named
- **ID:** B27
  - Behaviour: passkey challenge `claimActive` and `claimActiveForUser`: single use; wins once; null when the purpose differs, it is consumed, `expiresAt <= now` (strict) or the user differs; the claimed row is returned with `consumedAt` set and no stale managed instance
  - Source: `MongoDBPasskeyChallengeRepository`
- **ID:** B28
  - Behaviour: passkey credential `recordUsage` is a compare-and-swap on the stored `credentialRecord` (true once, false after a concurrent change) and detaches the credential
  - Source: `MongoDBPasskeyCredentialRepository`
- **ID:** B29
  - Behaviour: passkey credential reads and deletes: unique `credential_id`, `existsByCredentialId`, `findByCredentialId`, `findByUserId` (set equality, no sort), `deleteByUserId` leaves no stale managed instance
  - Source: `MongoDBPasskeyCredentialRepository`
- **ID:** B30
  - Behaviour: e-mail change request: consume by confirmation token and by cancellation token (SHA-256 of the plain token) removes and returns the row for exactly one caller; one pending request per user (a newer request replaces the older); `findByUserId` newest first; `deleteByUserId`; expiry is checked by the caller, not by the repository (to be observed whether expired rows
    linger)
  - Source: `MongoDBEmailChangeRequestRepository`
- **ID:** B31
  - Behaviour: unlink tombstone: `save` keeps the first tombstone of a user and provider account and ignores a later duplicate without error; `findByUserAndProviderAccount`; `delete`
  - Source: `MongoDBUnlinkedSocialIdentityRepository`
- **ID:** B32
  - Behaviour: social link and unlink: `removeAndRecordUnlink` writes the tombstone and removes the identity together, a lost race raises `SocialIdentityNotFoundException`; `saveAndForgetUnlink` stores the identity and deletes the tombstone together; duplicate keys map to `ProviderAlreadyLinkedException` or `ProviderAccountAlreadyLinkedException`; `findByUserId` oldest first
    (explicit `ORDER BY`)
  - Source: `MongoDBSocialIdentityRepository`
- **ID:** B33
  - Behaviour: `supersedeActiveBySessionId` marks every unrotated, unrevoked refresh token of the session except the given one as rotated with grace used, and managed instances are not stale afterwards
  - Source: `MongoDBAuthRefreshTokenRepository`
- **ID:** B34
  - Behaviour: `User` fields `hasPassword` (nullable; null reads as true), `pendingEmail` and `avatarKey` round trip; `avatarUrl` is derived on load and never stored
  - Source: `User`, `AvatarUrlHydrationListener`
