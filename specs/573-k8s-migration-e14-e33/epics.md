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

Grounding: today `docker-compose.yml` service `database` is `mongo:8.0`; `make start`, `behat`, load-test
targets and four workflows start `php database redis mailer localstack`.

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

| Task                                                                                                                                                                                            | Files                                                                             | Verify                                                                                                                                        |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| T21.2.1 Declare `uniq_users_normalized_email` partial index in the User ORM mapping and its migration; map `UniqueConstraintViolationException` to `DuplicateEmailException` by constraint name | `config/doctrine/User/User.orm.xml`, `migrations/Version*.php`, slice repository  | integration test: second insert with same normalized e-mail rejected; two empty values accepted; e-mail differing only by case/space rejected |
| T21.2.2 Implement cleanup command and prove `consumeIfActive` on expired and live rows                                                                                                          | `src/User/Infrastructure/Command/CleanupExpiredPendingTwoFactorCommand.php` (new) | integration test: expired removed, live untouched, boundary `expires_at == now` still consumable                                              |
| T21.2.3 Prototype the Valkey alternative (`GETDEL`, `HINCRBY`, TTL) for comparison only                                                                                                         | slice branch                                                                      | table in the result note: correctness, failure modes, loss behaviour                                                                          |
| T21.2.4 Record decision for OQ-2 and the `US-ADR-5` confirmation                                                                                                                                | S21.6 report                                                                      | reviewed by maintainers                                                                                                                       |

AC: Given two users with one normalized e-mail, When the second insert runs, Then the partial unique index
rejects it and empty values are excluded (this repository has no soft-delete; the org soft-delete wording is
replaced by the empty-value rule, finding F2). Given an expired pending 2FA row, When the cleanup runs, Then
it is gone and a live row is untouched.

### S21.3 Compare-and-swap, OAuth adapters and custom types

Org: 3 days · P0 wave 2 · Depends on: S21.1 · Human-only: no · Traces: FR-65 · Repo req: US-FR-32 (contributes to US-FR-25)

| Task                                                                                                                           | Files                                                                                                                    | Verify                                                                                         |
| ------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| T21.3.1 Port `markAsRotatedIfActive` and `markAsUsedIfUnused` to `UPDATE ... WHERE guard` with affected rows                   | slice `DoctrineAuthRefreshTokenRepository`, `DoctrineRecoveryCodeRepository`                                             | two-process race test: exactly one wins (barrier file, two PHP processes, two connections)     |
| T21.3.2 Port `AccessTokenManager` and `RefreshTokenManager` (FK `SET NULL`, `clearExpired` count, `persist_access_token` flag) | `src/OAuth/Infrastructure/Adapter/*` slice copies                                                                        | adapter integration tests; Behat `features/oauth.feature` refresh-token scenarios on the slice |
| T21.3.3 Port `DomainUuidType`, `OAuth2ScopeType` as DBAL types (UUID and jsonb)                                                | `src/Shared/Infrastructure/DoctrineType/DomainUuidType.php`, `src/OAuth/Infrastructure/DoctrineType/OAuth2ScopeType.php` | round trip equal; malformed UUID rejected; non-array scope rejected                            |
| T21.3.4 Record for each guard whether a version column was needed (expected: none)                                             | S21.6 report                                                                                                             | finding F1 confirmed or reversed                                                               |

AC: Given two writers on one row, When both update with the same guard, Then exactly one succeeds and zero
affected rows is the conflict. Given a UUID and a scope list, When values round-trip, Then they compare
equal and a malformed value is rejected (the org AC names a ULID type, which user-service does not have,
finding F12).

### S21.5 ORM paginator and prepared statements behind PgBouncer

Org: 3 days · P0 wave 4 · Depends on: S21.2, S21.3, S21.4 (core-service), S25.3 · Human-only: no · Traces:
FR-65, FR-14 · Repo req: US-FR-33 (contributes to US-FR-26)

Grounding: user-service does not use the API Platform ORM paginator (`doctrine: false`,
`UserCollectionProvider` returns `ArrayPaginator`), so that sub-case is recorded as not applicable.

| Task                                                                                                                                                                                    | Files                                                                    | Verify                                                                                |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------- |
| T21.5.1 Add a compose profile `pooler` (PgBouncer, transaction mode, prepared statements allowed per the S25.3 settings) in front of `database`                                         | `docker-compose.override.yml` (profile), `Makefile` `pg-pooler-up` (new) | slice suites pass through it                                                          |
| T21.5.2 Run the slice suites in the cluster through the Pooler of S25.3 with the `users` login                                                                                          | slice values, CI job                                                     | suite green; prepared statements and pagination of `UserCollectionProvider` unchanged |
| T21.5.3 Determine whether `doctrine:migrations:migrate` takes a session-level lock behind the Pooler (inspect `pg_locks`) and record the endpoint the PreSync Job must use (`US-ADR-7`) | slice note                                                               | recorded                                                                              |
| T21.5.4 Prototype the static check for forbidden session constructs                                                                                                                     | `scripts/pg_pooler_check.py` (new, slice)                                | fixtures fail as expected (finalised in S33.9)                                        |
| T21.5.5 Login isolation: `users` login connecting to database `core` is refused                                                                                                         | slice job                                                                | connection refused                                                                    |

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

| Task                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Files                                                                                                                                                                                                                                                       | Verify                               |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| T33.1.1 Persistence probe abstraction so one suite runs on either store                                                                                                                                                                                                                                                                                                                                                                                               | `tests/Integration/Support/PersistenceProbe.php` (interface), `MongoPersistenceProbe.php` now, `SqlPersistenceProbe.php` in S33.4                                                                                                                           | suite runs on ODM                    |
| T33.1.2 Pin the five League adapters through their interfaces (appendix A, B13 to B19)                                                                                                                                                                                                                                                                                                                                                                                | `tests/Integration/OAuth/Adapter/{Client,AccessToken,RefreshToken,AuthorizationCode}ManagerPinningTest.php`, `CredentialsRevokerPinningTest.php`                                                                                                            | green on ODM                         |
| T33.1.3 Pin each atomic guard including a two-process race (appendix A, B5 to B10, B25)                                                                                                                                                                                                                                                                                                                                                                               | `tests/Integration/User/Infrastructure/Repository/{AuthRefreshToken,RecoveryCode,PendingTwoFactor,AuthSession}GuardPinningTest.php`                                                                                                                         | green on ODM, race yields one winner |
| T33.1.4 Pin repository semantics (appendix A, B1 to B4, B11, B12, B20 to B26)                                                                                                                                                                                                                                                                                                                                                                                         | `tests/Integration/User/Infrastructure/Repository/*PinningTest.php`                                                                                                                                                                                         | green on ODM                         |
| T33.1.5 Pin type round trips (B18, B21, B22)                                                                                                                                                                                                                                                                                                                                                                                                                          | `tests/Integration/Persistence/TypeRoundTripPinningTest.php`                                                                                                                                                                                                | green on ODM                         |
| T33.1.6 Tag the Behat scenarios that exercise the pinned flows and make them selectable                                                                                                                                                                                                                                                                                                                                                                               | `features/oauth.feature`, `token_refresh.feature`, `two_factor_auth.feature`, `session_lifecycle.feature`, `password_reset.feature`, `oauth_social.feature`, `user_operations.feature` (tags `@pinned-persistence`), `Makefile` target `behat-pinned` (new) | `make behat-pinned` green            |
| T33.1.7 Mutation evidence: break four behaviours on a scratch branch (drop the revoked guard, remove unlinking in `clearExpired`, make `list` any-of, drop the expiry predicate) and show the suite fails                                                                                                                                                                                                                                                             | PR description                                                                                                                                                                                                                                              | four red runs recorded               |
| T33.1.8 Observe B19 (orphan tokens after client removal) and B23 (invalid id lookup) on ODM and record the result as the pinned truth; if the truth is an error, raise it with maintainers before S33.5                                                                                                                                                                                                                                                               | PR description                                                                                                                                                                                                                                              | decision recorded                    |
| T33.1.9 Behat contexts and support classes reach persistence only through repository interfaces or the probe, so S33.4 does not break them (today ODM appears in five `tests/Behat/UserContext/*` files (`DocumentManagerResetter`, its exception, `SessionLifecycleContext`, `SignInSecurityContext`, `TokenResponseContext`), `HealthCheckContext/HealthCheckContext.php`, `UserGraphQLContext/UserGraphQLRequestExecutor.php` and `Support/EnvironmentKernel.php`) | `tests/Behat/**`, `tests/Unit/Behat/Support/**`                                                                                                                                                                                                             | `make behat` green on ODM            |

AC: Given the current ODM code, When the pinning tests run, Then they pass. Given a changed behaviour after
the move, When the same tests run, Then they fail (T33.1.7).

### S33.2 Schema design and conventions

Org: 3 days · P3 wave 2 · Depends on: S33.1 · Human-only: no · Traces: FR-66 · Repo req: US-FR-19

| Task                                                                                                                                                    | Files                                           | Verify                                                        |
| ------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------- |
| T33.2.1 Confirm the table design of `architecture.md` section 3 against factories, fixtures and tests (id widths, `user_id` as non-UUID subject)        | `docs/design-and-architecture.md` (new section) | reviewed                                                      |
| T33.2.2 Query-to-index table: every repository method and adapter query mapped to an index (skill `query-performance-analysis`, adapted for PostgreSQL) | same document                                   | every query has an index or a documented scan on a tiny table |
| T33.2.3 Decide OQ-3 (foreign keys) and the redundant `social_identities(user_id)` index                                                                 | same document                                   | decision recorded                                             |
| T33.2.4 Tenant-key review: no table keyed by a customer tenant                                                                                          | same document                                   | checklist signed                                              |

AC: Given the design, When reviewed, Then every collection has a table, a key and an index plan. Given a
table keyed by a customer tenant, When reviewed, Then it is rejected.

### S33.3 Entities and expand-only migrations

Org: 5 days · P3 wave 3 · Depends on: S33.2 · Human-only: no · Traces: FR-66 · Repo req: US-FR-20

| Task                                                                                                                                                 | Files                                                                                                                             | Verify                                                                          |
| ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| T33.3.1 Dependencies and extension                                                                                                                   | `composer.json`, `composer.lock`, `Dockerfile` (`pdo_pgsql`, all stages), `config/bundles.php`                                    | `make composer-validate`, `make build`                                          |
| T33.3.2 Doctrine configuration: DBAL url, `serverVersion`, timeouts, five types, three mapping roots (`US-ADR-1`, `US-ADR-7`)                        | `config/packages/doctrine.yaml`, `config/packages/doctrine_migrations.yaml`, `.env` (`DATABASE_URL`)                              | container boots                                                                 |
| T33.3.3 Eleven `*.orm.xml` mappings and the superclass, one per `config/doctrine/**/*.mongodb.xml` sibling                                           | `config/doctrine/User/*.orm.xml`, `config/doctrine/OAuth/Domain/SocialIdentity.orm.xml`, `config/doctrine/OAuth/League/*.orm.xml` | `doctrine:schema:validate` clean                                                |
| T33.3.4 Initial migration (expand-only: create tables, indexes, constraints)                                                                         | `migrations/Version<timestamp>Initial.php`                                                                                        | migrates a clean PG 19 database                                                 |
| T33.3.5 Migration lint: reject drops, renames, narrowing type changes and added NOT NULL without default                                             | `scripts/migration_lint.py` (new), `Makefile` `migration-lint` (new), CI step                                                     | fixtures: a contract step in the same release fails                             |
| T33.3.6 Real migration targets replacing the MongoDB echo targets; `setup-test-db`, `setup-load-test-db`, `load-fixtures`, `reset-db` use migrations | `Makefile`, `tests/CLI/bats/make_general_tests.bats` (assertion on the removed note)                                              | `make setup-test-db` creates all tables                                         |
| T33.3.7 Domain docblocks "for Doctrine ODM hydration" updated; no attributes added                                                                   | `src/User/Domain/Entity/User.php`, `PendingTwoFactor.php`, `src/OAuth/Domain/Entity/SocialIdentity.php`                           | `make deptrac` green                                                            |
| T33.3.8 Schema integration test                                                                                                                      | `tests/Integration/Persistence/SchemaTest.php`                                                                                    | all 11 tables, FKs, indexes asserted from `information_schema` and `pg_indexes` |

AC: Given a clean database, When migrations run, Then all tables exist. Given a migration that drops a
column used by the previous release, When reviewed, Then it is rejected (T33.3.5).

### S33.4 Seven repositories ported

Org: 5 days · P3 wave 4 · Depends on: S33.3 · Human-only: no · Traces: FR-66 · Repo req: US-FR-21

New class names replace the `MongoDB` prefix with `Doctrine` (the `Orm` prefix is avoided to keep names
stable if the mapper changes); directory unchanged (`src/*/Infrastructure/Repository/`).

| Task                                                                                                                                                                                                                                                                                                                                                                   | Files                                                                                                                                                              | Verify                                               |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------- |
| T33.4.1 `DoctrineUserRepository`: `ServiceEntityRepository`, normalize on save, `IN` and case-insensitive finders on `normalized_email`, batch persist per `USER_INSERT_BATCH_SIZE` in one transaction per batch, `deleteAll` as `DELETE`, duplicate mapping by constraint name, `resetManager()` on failure (`US-ADR-8`); drop the legacy `$expr` branch (`US-ADR-4`) | `src/User/Infrastructure/Repository/DoctrineUserRepository.php`                                                                                                    | pinning B1 to B4, B21 to B24 on PG                   |
| T33.4.2 `DoctrineAuthSessionRepository`, `DoctrineAuthRefreshTokenRepository` (non-guard methods; guards in S33.8), `DoctrinePasswordResetTokenRepository`, `DoctrinePendingTwoFactorRepository`, `DoctrineRecoveryCodeRepository`, `DoctrineSocialIdentityRepository`                                                                                                 | same directory and `src/OAuth/Infrastructure/Repository/`                                                                                                          | pinning B7 to B12, B20, B26 on PG                    |
| T33.4.3 Switch aliases and wiring                                                                                                                                                                                                                                                                                                                                      | `config/services.yaml` lines for the seven repositories and `CachedUserRepository` inner service                                                                   | Behat user flows green                               |
| T33.4.4 `SqlPersistenceProbe` so the S33.1 suite runs on PG                                                                                                                                                                                                                                                                                                            | `tests/Integration/Support/SqlPersistenceProbe.php`                                                                                                                | pinning suite green on PG                            |
| T33.4.5 Unit tests rewritten for the new repositories (replace the 11 `tests/Unit/User/Infrastructure/Repository/MongoDB*.php` tests and test cases, adapt `CachedUserRepositoryTestCase.php`, and replace `tests/Unit/OAuth/Infrastructure/Repository/MongoDBSocialIdentityRepositoryTest.php`) keeping 100 percent line coverage and MSI 100                         | `tests/Unit/**`                                                                                                                                                    | `make unit-tests`, `make infection`                  |
| T33.4.6 Repository integration tests on PostgreSQL 19, one per repository                                                                                                                                                                                                                                                                                              | `tests/Integration/User/Infrastructure/Repository/Doctrine*Test.php`, `tests/Integration/OAuth/Infrastructure/Repository/DoctrineSocialIdentityRepositoryTest.php` | `make integration-tests`                             |
| T33.4.7 Grep gate: no ODM query builder or MongoDB operators in `src/`                                                                                                                                                                                                                                                                                                 | `Makefile` `no-odm-operators-check` (new)                                                                                                                          | fails on `->field(`, `$expr`, `updateMany(` fixtures |
| T33.4.8 Worker lifecycle tests: after a failed flush the next call works (`US-ADR-8`)                                                                                                                                                                                                                                                                                  | `tests/Integration/Persistence/EntityManagerResetTest.php`; `make memory-tests` ids updated                                                                        | green                                                |

AC: Given each repository, When its integration tests run, Then they pass on PostgreSQL 19. Given a raw
query using MongoDB operators, When the grep gate runs, Then it fails.

### S33.5 League OAuth persistence adapters ported

Org: 5 days · P3 wave 5 · Depends on: S33.4 · Human-only: no · Traces: FR-66 · Repo req: US-FR-22

| Task                                                                                                                                                                                             | Files                                                                                                                                                                                 | Verify                                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| T33.5.1 Five DBAL types: `domain_uuid`, `oauth2_scope`, `oauth2_grant`, `oauth2_redirect_uri`, `oauth_provider` (remove `closureToMongo` and `closureToPHP`)                                     | `src/Shared/Infrastructure/DoctrineType/DomainUuidType.php`, `src/OAuth/Infrastructure/DoctrineType/*.php`                                                                            | B18; tests in `tests/Unit/OAuth/Infrastructure/DoctrineType/**` and `tests/Unit/Shared/Infrastructure/DoctrineType/**` rewritten (9 files) |
| T33.5.2 `ClientManager`: save with `PreSaveClientEvent`, `find`, `remove`, `list` with jsonb containment (`@>`) for grants, redirect URIs and scopes                                             | `src/OAuth/Infrastructure/Adapter/ClientManager.php`                                                                                                                                  | B16                                                                                                                                        |
| T33.5.3 `AccessTokenManager`: `persist_access_token` honoured, `clearExpired` single `DELETE` relying on FK `SET NULL`, count returned                                                           | `.../AccessTokenManager.php`                                                                                                                                                          | B13                                                                                                                                        |
| T33.5.4 `RefreshTokenManager`, `AuthorizationCodeManager` (refresh after flush), `CredentialsRevoker` (by user identifier and by client, DQL bulk updates, refresh tokens through access tokens) | `.../RefreshTokenManager.php`, `AuthorizationCodeManager.php`, `CredentialsRevoker.php`                                                                                               | B14, B15, B17                                                                                                                              |
| T33.5.5 Seed and fixture classes using `DocumentManager`                                                                                                                                         | `src/Shared/Infrastructure/Fixture/Seeder/SchemathesisOAuthSeeder.php`, `src/User/Infrastructure/Fixture/Command/AttachLoadTestAccessTokensCommand.php`, `app:seed-test-oauth-client` | `make setup-test-db`, `make schemathesis-validate`                                                                                         |
| T33.5.6 Unit tests for the five adapters rewritten (`tests/Unit/OAuth/Infrastructure/Adapter/*`) at 100 percent and MSI 100                                                                      | `tests/Unit/OAuth/Infrastructure/Adapter/**`                                                                                                                                          | `make unit-tests`, `make infection`                                                                                                        |
| T33.5.7 Behat OAuth scenarios and the pinning suite on the adapters                                                                                                                              | `features/oauth.feature`, `oauth_social.feature`, `tests/Behat/OAuthContext/**`                                                                                                       | `make behat`, pinning suite unchanged                                                                                                      |

AC: Given the pinning tests, When run on the ORM adapters, Then they pass unchanged. Given a refresh token
reused, When validated, Then it is rejected as before.

### S33.6 Partial unique index on `normalizedEmail`

Org: 2 days · P3 wave 4 · Depends on: S33.3 · Human-only: no · Traces: FR-66 · Repo req: US-FR-23

| Task                                                                                               | Files                                                                         | Verify                  |
| -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ----------------------- |
| T33.6.1 Index in mapping and migration as designed in S21.2                                        | `config/doctrine/User/User.orm.xml`, migration                                | `schema:validate` clean |
| T33.6.2 Constraint-name mapping to `DuplicateEmailException` for single and batch saves            | `DoctrineUserRepository`                                                      | B1, B4 on PG            |
| T33.6.3 Race test: two processes register the same e-mail, one wins, one `DuplicateEmailException` | `tests/Integration/User/Infrastructure/Repository/DuplicateEmailRaceTest.php` | green                   |
| T33.6.4 Behat: registration with a differently cased duplicate returns the existing error          | `features/user_operations.feature`                                            | `make behat`            |

AC: Given two active users with one normalized e-mail, When the second is inserted, Then the index rejects
it. Given an empty normalized e-mail on two rows, When inserted, Then both succeed (replaces the org
soft-delete scenario, F2).

### S33.7 `PendingTwoFactor` TTL replacement

Org: 2 days · P3 wave 4 · Depends on: S33.3, S21.6 (repo adds S14.7 for T33.7.2, the CronJob template; the command can merge first, IR-U04) · Human-only: no · Traces: FR-66 · Repo req: US-FR-24

| Task                                                                                                      | Files                                                                       | Verify                                       |
| --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | -------------------------------------------- |
| T33.7.1 Cleanup command with bounded batches and a `--before` option                                      | `src/User/Infrastructure/Command/CleanupExpiredPendingTwoFactorCommand.php` | integration test: expired removed, live kept |
| T33.7.2 CronJob template and values (`schedule: */5 * * * *`, concurrency forbid)                         | `deploy/chart/templates/cronjob-cleanup.yaml`, `values.yaml`                | helm-unittest render test                    |
| T33.7.3 Remove the TTL index from the mapping (it never existed in ORM) and note it in `docs/security.md` | docs                                                                        | doc-sync                                     |

AC: Given an expired row, When the cleanup runs, Then it is removed. Given a live row, When the cleanup
runs, Then it is kept.

### S33.8 Compare-and-swap as `UPDATE ... WHERE version = ?`

Org: 3 days · P3 wave 5 · Depends on: S33.4 · Human-only: no · Traces: FR-66 · Repo req: US-FR-25

Org title kept. Repo reading (finding F1): there is no version column; the compare-and-swap is the guard
form `UPDATE ... WHERE <guard>` of `US-ADR-3`, with zero affected rows as the conflict.

| Task                                                                                                                                                              | Files                                                              | Verify                                                       |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------ |
| T33.8.1 `markAsRotatedIfActive`, `markGraceUsedIfEligible`, `markAsUsedIfUnused`, `consumeIfActive` as single statements returning affected rows                  | the Doctrine repositories                                          | B5, B6, B9, B10                                              |
| T33.8.2 `revokeBySessionId`, `revokeOtherActiveByUserId`, `deleteByUserId` bulk statements with identity-map handling                                             | same                                                               | B7, B8, B24, B25                                             |
| T33.8.3 Delete `MongoDBWriteResultCounter` (it has no dedicated test; its branches are covered through the repository tests); counts come from `executeStatement` | `src/User/Infrastructure/Repository/MongoDBWriteResultCounter.php` | gates                                                        |
| T33.8.4 Concurrency tests with N=8 parallel processes against each guard                                                                                          | `tests/Integration/Concurrency/*GuardRaceTest.php`                 | exactly one winner per run, 50 repetitions in CI-stable form |
| T33.8.5 Retry-after-conflict test: loser re-reads and succeeds on the new state where that is valid                                                               | same                                                               | green                                                        |

AC: Given two concurrent writers, When both update, Then one wins and the other gets the conflict. Given a
retry after a conflict, When it re-reads, Then it succeeds on the new version.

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

| Task                                                                                                                                                                                                                                                                                                                  | Files                                                                                                                  | Verify                                                                                                                                                                                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| T33.10.1 Remove ODM and Mongo packages and extension                                                                                                                                                                                                                                                                  | `composer.json`, `composer.lock`, `Dockerfile` (`MONGODB_*` args, pecl block), `config/bundles.php`                    | composer gate over `require` and non-dev lock packages: no `mongodb/*`, `doctrine/mongodb-odm*`, `api-platform/doctrine-odm`, `ext-mongodb`; `mongodb/mongodb` may remain in `require-dev` only while the A1-false tooling of S33.11 exists (`US-ADR-14`) |
| T33.10.2 Delete mappings and config                                                                                                                                                                                                                                                                                   | `config/doctrine/**/*.mongodb.xml` (12), `config/packages/doctrine_mongodb.yaml`, ODM wiring in `config/services.yaml` | boot clean                                                                                                                                                                                                                                                |
| T33.10.3 Delete obsolete code: `MongoDB*Repository` x7, `MongoDBWriteResultCounter`, Backfill command trio and their tests (`tests/Unit/User/Infrastructure/Command/BackfillUserNormalizedEmails*`)                                                                                                                   | `src/User/Infrastructure/**`                                                                                           | `make deptrac`, `make psalm`                                                                                                                                                                                                                              |
| T33.10.4 `DBCheckSubscriber` on DBAL `SELECT 1`; unit and integration tests                                                                                                                                                                                                                                           | `src/Internal/HealthCheck/Infrastructure/EventSubscriber/DBCheckSubscriber.php`                                        | `features/health_check.feature`                                                                                                                                                                                                                           |
| T33.10.5 Entrypoint waits on PostgreSQL (`dbal:run-sql 'SELECT 1'`) instead of `doctrine:mongodb:mapping:info`                                                                                                                                                                                                        | `infrastructure/docker/php/docker-entrypoint.sh`                                                                       | container starts                                                                                                                                                                                                                                          |
| T33.10.6 Tests and tooling that name MongoDB: Behat `EnvironmentKernel`, GraphQL memory test case service ids, `tests/Load/run-worker-memory-soak.sh`, `docker-compose.load-tests.yml`, Bats assertion, `DocumentDbTlsRuntimeConfigTest` (replace by a PostgreSQL `sslmode` config test)                              | listed files                                                                                                           | `make behat`, `make memory-tests`, `make bats`                                                                                                                                                                                                            |
| T33.10.7 Gate: `no-odm-check` over composer, config, src and tests (`DocumentManager`, `Doctrine\ODM`, `MongoDB\`, `mongodb`) with an allow-list of exactly the three S33.11 legacy-tooling files (`US-ADR-14`)                                                                                                       | `Makefile`                                                                                                             | fails on fixtures                                                                                                                                                                                                                                         |
| T33.10.8 Docs and diagrams: `docs/*.md` Mongo mentions, `README.md`, `workspace.dsl` database component                                                                                                                                                                                                               | docs, `workspace.dsl`                                                                                                  | `structurizr-architecture-sync` applied                                                                                                                                                                                                                   |
| T33.10.9 Optional **[protected]** cleanup: stale `phpinsights.php` exempt entries are harmless and left untouched; any `deptrac.yaml` change is requested only if `make deptrac` demands it                                                                                                                           | none expected                                                                                                          | `make ci`                                                                                                                                                                                                                                                 |
| T33.10.10 Full run                                                                                                                                                                                                                                                                                                    | `make ci`, `make memory-tests`, `make smoke-load-tests`                                                                | thresholds at or above today's values                                                                                                                                                                                                                     |
| T33.10.11 Report to maintainers (not edited by the story): `.claude/php-sdlc.yml` still says `persistence.mapper: doctrine-odm`, `engine: mongodb` and `capabilities.observability_emf: true`; skills `database-migrations`, `query-performance-analysis`, `observability-instrumentation` describe MySQL, ODM or EMF | list in the PR description                                                                                             | maintainer issue opened                                                                                                                                                                                                                                   |

AC: Given the repository, When dependencies are listed, Then no MongoDB driver or ODM remains. Given the
mutation test and quality gates, When run, Then thresholds stay at or above current values.

### S33.11 Export tool and dual-read verifier

Org: 5 days · P3 wave 5 · Depends on: S33.4 · Human-only: no · Traces: FR-73 · Repo req: US-FR-28

| Task                                                                                                                                                                                                                                                                        | Files                                                                                                                                                                                                                                                                         | Verify                                      |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| T33.11.1 Read-only legacy source adapter over a MongoDB-compatible store (BSON to canonical arrays); `mongodb/mongodb` in `require-dev`, `ext-mongodb` only in a `legacy_migration` image stage, services registered only in the `legacy` Symfony environment (`US-ADR-14`) | `src/User/Infrastructure/Adapter/LegacyStoreReader.php` (existing `Adapter` directory), `composer.json` (`require-dev`), `Dockerfile` (`legacy_migration` stage), `config/services_legacy.yaml` (new), `config/services.yaml` (exclude the three files from the default scan) | fixture store reads all 11 collections      |
| T33.11.2 `app:export-legacy-store`: batches through the ORM mapping, computes `normalized_email`, reports collisions, resumable by collection and last id, `--dry-run`                                                                                                      | `src/User/Infrastructure/Command/ExportLegacyStoreCommand.php`                                                                                                                                                                                                                | counts equal on a fixture store             |
| T33.11.3 `app:verify-legacy-store`: counts, per-record canonical hash at millisecond precision, table checksum, report file                                                                                                                                                 | `src/User/Infrastructure/Command/VerifyLegacyStoreCommand.php`                                                                                                                                                                                                                | a mutated record is reported                |
| T33.11.4 Rehearsal compose profile with a MongoDB fixture container (not in the production image)                                                                                                                                                                           | `docker-compose.rehearsal.yml` (new), `Makefile` `rehearsal-up`                                                                                                                                                                                                               | fixture import works                        |
| T33.11.5 Tests: unit at 100 percent, integration with the fixture store                                                                                                                                                                                                     | `tests/Unit/**`, `tests/Integration/Migration/**`                                                                                                                                                                                                                             | `make unit-tests`, `make integration-tests` |

AC: Given a fixture store, When exported and imported, Then counts equal and the dual-read finds no
difference. Given a changed record, When verified, Then the verifier reports it. Sequencing note: S33.10
removes the MongoDB driver from the production image, so the tools run from the separate `legacy_migration`
image stage defined in T33.11.1 with `APP_ENV=legacy` and are not part of the runtime image (`US-ADR-14`);
the S33.10 gates are scoped so they pass with the tooling present (independent review IR-U01).

### S33.12 Data-migration rehearsal in test

Org: 3 days · P3 wave 6 · Depends on: S33.11, S30.3 (repo adds S14.7 for the import Job template, IR-U04) · Human-only: yes (freeze and switch decisions) · Traces:
FR-73 · Repo req: US-FR-29 (contributes to US-FR-15) · Conditional on A1-false

| Task                                                                                         | Files                                            | Verify                                   |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------ | ---------------------------------------- |
| T33.12.1 Runbook for the rehearsal (restore snapshot copy, export, import, verify, record)   | `docs/data-migration-runbook.md` (new)           | reviewed by a maintainer                 |
| T33.12.2 Import Job template gated by `import.enabled=false` default                         | `deploy/chart/templates/job-import.yaml`, values | helm-unittest: absent by default         |
| T33.12.3 Rehearsal execution and report (counts, indexes, checksums, freeze time)            | report attached to #572                          | sign-off by the product owner            |
| T33.12.4 Failure path: on mismatch the rehearsal fails and the old store stays authoritative | runbook section                                  | exercised once with a planted difference |

AC: Given the copy, When the rehearsal runs, Then counts, indexes and checksums match and the freeze
duration is recorded. Given a mismatch, When verified, Then the rehearsal fails and the old store stays
authoritative.

## Section 3. E14 Run user-service on Kubernetes (#573)

Epic goal and org counts: 13 stories, 39 planned engineer-days, phase P3, depends on E2, E8, E9, E13, E16,
E28, E33. Repository decisions: `US-ADR-9` to `US-ADR-13`.

### S14.1 Production-ready image

Org: 3 days · P3 wave 2 · Depends on: S13.1 · Human-only: no · Traces: FR-58 · Repo req: US-FR-1, US-FR-2, US-FR-3, US-FR-4

| Task                                                                                                                                                                                                                                                                                                                                                                                                     | Files                                                                                                                                                                                               | Verify                                           |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| T14.1.1 Split `Dockerfile` into `runtime_base` (runtime libraries only; no git, composer, curl build deps, make, bash), `vendor_build` (composer install `--no-dev`, autoload dump, cache warmup), `frankenphp_prod` (non-root uid 10001, `COPY --chown`, no `.env*`, `APP_RUNTIME_OPTIONS={"disable_dotenv":true}` instead of `composer dump-env prod`), keep `frankenphp_dev`; digests for base images | `Dockerfile`, `.dockerignore` (`.env`, `.env.*`, `config/jwt/*.pem`)                                                                                                                                | image test                                       |
| T14.1.2 Read-only root: Caddy listens on 8080 (app) and 9090 (management), `admin off`, writable paths only on emptyDir (`/tmp`, `/data`, `/config`, `var/cache` pre-warmed)                                                                                                                                                                                                                             | `infrastructure/docker/caddy/Caddyfile.prod`, `worker.Caddyfile`, `infrastructure/docker/php/conf.d/app.prod.ini`                                                                                   | container runs with `--read-only`                |
| T14.1.3 `GET /healthz` liveness (no downstream call) and route                                                                                                                                                                                                                                                                                                                                           | `src/Internal/HealthCheck/Application/Controller/LivenessController.php` (new), `config/routes.yaml`                                                                                                | `features/health_check.feature`, unit test       |
| T14.1.4 Readiness requires the key material: JWT, OAuth, 2FA keys present and readable; missing key fails `/api/health` and not `/healthz`                                                                                                                                                                                                                                                               | `src/Internal/HealthCheck/Infrastructure/EventSubscriber/KeyMaterialCheckSubscriber.php` (new)                                                                                                      | Behat: key file removed gives not ready and live |
| T14.1.5 Keys from a Secret only: remove `lexik:jwt:generate-keypair` from the entrypoint and `post-install-cmd` for non-dev; reject the committed dev `APP_SECRET` in prod; permission check for mounted files (0440)                                                                                                                                                                                    | `infrastructure/docker/php/docker-entrypoint.sh`, `composer.json`, `Makefile` `check-jwt-key-permissions`, `tests/Integration/Auth/ProductionConfigValidationTest.php`, `JwtKeyPermissionsTest.php` | tests green                                      |
| T14.1.6 Timeout inventory and settings (#533): DBAL `connect_timeout`, role `statement_timeout`, Valkey `timeout`/`read_timeout` in DSN, SMTP `timeout`, Kafka socket timeout, OAuth provider timeouts (existing), Caddy `read_body`/`write` timeouts, PHP `max_execution_time`                                                                                                                          | `config/packages/*.yaml`, `.env`, `docs/performance-frankenphp.md`                                                                                                                                  | `tests/Unit/Config/TimeoutConfigTest.php`        |
| T14.1.7 Image test target and Trivy gate: uid not 0, root read-only, absent binaries (`composer`, `git`, `make`, `bash`, `curl` build deps), no `.env*`, no `*.pem`                                                                                                                                                                                                                                      | `tests/CLI/bats/image_tests.bats` (new), `Makefile` `image-test`, `image-scan` (new, Trivy pinned by digest)                                                                                        | bats and Trivy green                             |
| T14.1.8 Remove `HEALTHCHECK curl localhost:2019` (probes replace it)                                                                                                                                                                                                                                                                                                                                     | `Dockerfile`                                                                                                                                                                                        | n/a                                              |

AC: Given the image, When scanned and run, Then it is non-root with a read-only root and Trivy shows no
critical finding. Given a missing key Secret, When the pod starts, Then readiness fails and liveness stays up.
Repo additions: the container listens on 8080 (chart `service.port`), and `make openapi-diff` and the GraphQL
inspector stay unchanged because `/healthz` is a plain Symfony route, not an API Platform resource.

### S14.2 Idempotent consumers (#531)

Org: 3 days · P3 wave 3 · Depends on: S13.3 (repo adds S33.3 for the idempotency table, see readiness RF-1) · Human-only: no · Traces: FR-58 · Repo req: US-FR-5

| Task                                                                                                                                                                                                                                                                                                                                                   | Files                                                                                                                            | Verify                                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| T14.2.1 Handler inventory with strategy and decision per subscriber (table in `docs/design-and-architecture.md`): `SendEmailMessage` handler (message id), `UserRegisteredBatchMessageHandler` (id and unique e-mail; duplicate of the same user id is success), `DomainEventMessageHandler` subscribers (retryable and idempotent versus best effort) | docs                                                                                                                             | reviewed                                 |
| T14.2.2 Declare strategy through the E13 contract (`IdempotentHandlerInterface` or attribute) on every handler and subscriber                                                                                                                                                                                                                          | `src/**/MessageHandler/*`, `src/**/EventSubscriber/*`, `src/Shared/Infrastructure/Bus/Event/Async/DomainEventMessageHandler.php` | unit tests                               |
| T14.2.3 Deterministic ids for non-transactional effects (e-mail): `sha256(eventId . subscriber)`                                                                                                                                                                                                                                                       | `ConfirmationEmailSentEventSubscriber`, `PasswordResetEmailSentEventSubscriber`, `UserRegisteredEventSubscriber` and peers       | double-delivery test sends one mail      |
| T14.2.4 Failure policy change per subscriber (`US-ADR-9`)                                                                                                                                                                                                                                                                                              | `DomainEventMessageHandler`                                                                                                      | tests for retry versus best effort       |
| T14.2.5 Static check: every class implementing the handler or subscriber contracts declares a strategy                                                                                                                                                                                                                                                 | `tests/Unit/Architecture/IdempotencyDeclarationTest.php` (reflection over container tags)                                        | fails on a fixture without a declaration |
| T14.2.6 Double-delivery tests with the real database and in-memory transport                                                                                                                                                                                                                                                                           | `tests/Integration/Messaging/DoubleDeliveryTest.php`                                                                             | one effect per message                   |

AC: Given a message delivered twice, When handled, Then the effect happens once. Given a handler without an
idempotency key, When the static check runs, Then it fails.

### S14.3 Kafka through the shared transport and `user.events.v1`

Org: 5 days · P3 wave 4 · Depends on: S14.2, S13.6, S5.2 (repo adds S33.4: the outbox row is written in the same PostgreSQL transaction as the aggregate, so the aggregates must already be on the ORM; the story slides to wave 5 with no critical-path effect, finding F13, IR-U03) · Human-only: no · Traces: FR-58 · Repo req: US-FR-6

| Task                                                                                                                                                                                                                                                                | Files                                                                                                                                                                | Verify                                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| T14.3.1 Require the shared transport package and `ext-rdkafka` (arm64 verified by S24.1)                                                                                                                                                                            | `composer.json`, `Dockerfile`                                                                                                                                        | `make build` on both architectures                        |
| T14.3.2 Transports and routing per `US-ADR-9`, `auto_setup: false`, retry and DLQ topics, removal of the four SQS DSNs and `failed-*` env keys                                                                                                                      | `config/packages/messenger.yaml`, `.env`, `.env.test`, `config/packages/load_test/messenger.yaml`                                                                    | `make start` with Kafka                                   |
| T14.3.3 Outbox: events recorded by aggregates are written to `outbox_messages` inside the command transaction; relay worker publishes with key = user id; replaces `ResilientAsyncEventDispatcher`, `MessengerAsyncEventDispatcher` and `SqsDispatchFailureMetric*` | `src/Shared/Infrastructure/Bus/Event/Async/*`, command bus transaction middleware wiring in `config/services.yaml`                                                   | crash-before-publish test: one record after relay restart |
| T14.3.4 `user.events.v1` payload and schema contract (envelope from `contracts/event-envelope/`), allow-list of fields (OQ-1), UUID v7 event id                                                                                                                     | `src/Shared/Infrastructure/Bus/Event/Async/DomainEventEnvelopeFactory.php`, `contracts/user.events.v1.schema.json` (new)                                             | schema contract test; PII test                            |
| T14.3.5 Topics declared for the `kafka-provision` Job                                                                                                                                                                                                               | `deploy/chart/values.yaml` (`kafka.topics`, `kafka.acls` prefix `user.`)                                                                                             | helm-unittest                                             |
| T14.3.6 Compose Kafka (single KRaft broker, pinned) and provisioning script; delete LocalStack service and `init-aws.sh`                                                                                                                                            | `docker-compose.override.yml`, `docker-compose.load-tests.yml`, `infrastructure/docker/php/init-aws.sh`, `Makefile` service lists, `.github/workflows/infection.yml` | `make start`, `make behat`                                |
| T14.3.7 Tests with Kafka: key equals user id, retry and DLQ routing, relay exactly once to outbox                                                                                                                                                                   | `tests/Integration/Messaging/*`, `features/user_operations.feature` (event observed)                                                                                 | green                                                     |

AC: Given a user change, When saved, Then `user.events.v1` carries the event with the user id as key. Given
a crash before publish, When the relay restarts, Then the event is published once.

### S14.4 Prometheus metrics, health check and JSON logs

Org: 3 days · P3 wave 3 · Depends on: S13.5 · Human-only: no · Traces: FR-58, FR-54 · Repo req: US-FR-7, US-FR-8

| Task                                                                                                                                                                            | Files                                                                                                    | Verify                           |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | -------------------------------- |
| T14.4.1 One-day spike: APCu adapter for web workers, Valkey adapter or OTLP for consumers; record the choice                                                                    | `docs/performance.md` note                                                                               | recorded                         |
| T14.4.2 `PrometheusBusinessMetricsEmitter` implementing `BusinessMetricsEmitterInterface`; alias switched                                                                       | `src/Shared/Infrastructure/Observability/Emitter/`, `config/services.yaml`                               | metric names and labels asserted |
| T14.4.3 Delete EMF (53 files under `src/Shared/**/Observability/**` that are EMF-specific, `EmfLogFormatter`, `AWS_EMF_NAMESPACE`) and keep the metric value objects still used | `src/Shared/Infrastructure/Observability/**`, `.env`                                                     | `make psalm`, coverage 100       |
| T14.4.4 `/metrics` on the management listener; not part of `deploy/routes/user-service.json`                                                                                    | `Caddyfile.prod`                                                                                         | scrape test                      |
| T14.4.5 JSON logs with trace id and PII scrub (#471 scope for touched paths): `JsonLogFormatter` replaces `EmfLogFormatter` in the existing `Formatter` directory               | `config/packages/monolog.yaml`, `src/Shared/Infrastructure/Observability/Formatter/JsonLogFormatter.php` | log-line test                    |
| T14.4.6 `BrokerCheckSubscriber` to a Kafka metadata check; `DBCheckSubscriber` in S33.10                                                                                        | `src/Internal/HealthCheck/Infrastructure/EventSubscriber/BrokerCheckSubscriber.php`                      | unit and Behat                   |
| T14.4.7 Grep gate `no-emf-check`                                                                                                                                                | `Makefile`                                                                                               | fails on fixtures                |
| T14.4.8 **[protected]** `deptrac.yaml` layers `Prometheus` and `OpenFeature` added, requested through the label                                                                 | `deptrac.yaml`                                                                                           | `make deptrac`                   |
| T14.4.9 `observability-instrumentation` skill is stale after this story; report to maintainers                                                                                  | run summary of the PR                                                                                    | noted                            |

AC: Given a request, When logged, Then the line is JSON with a trace id and no PII. Given EMF classes, When
the grep gate runs, Then CI fails.

### S14.5 SMTP mail and AWS dependency removal

Org: 3 days · P3 wave 5 · Depends on: S14.3 · Human-only: no · Traces: FR-58, FR-54 · Repo req: US-FR-9

| Task                                                                                                                                                   | Files                                                                                            | Verify                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | -------------------------------------- |
| T14.5.1 Remove `aws/aws-sdk-php`, `symfony/amazon-sqs-messenger`, `symfony/amazon-mailer`                                                              | `composer.json`, `composer.lock`                                                                 | `composer audit`, composer gate        |
| T14.5.2 Remove `Aws\Sqs\SqsClient` services (default and three local test variants) and AWS env keys                                                   | `config/services.yaml` (lines 406, 557 to 576), `.env`, `.env.test`                              | boot clean                             |
| T14.5.3 SMTP DSN documented and set through the chart (Secret)                                                                                         | `docs/advanced-configuration.md` (replace the SES task-role section), `deploy/chart/values.yaml` | mail integration test with MailCatcher |
| T14.5.4 Remove LocalStack and AWS service lists from make targets and workflows                                                                        | `Makefile`, `docker-compose.override.yml`, `.github/workflows/*.yml`                             | `make ci`                              |
| T14.5.5 **[protected]** remove the `Aws` layer and its ruleset entries                                                                                 | `deptrac.yaml`                                                                                   | `make deptrac`                         |
| T14.5.6 Gate `no-aws-check`: no `aws/`, `Aws\`, `amazon-`, `AWS_`, `ecr` in composer, src, config, compose (workflow exceptions are removed in S14.13) | `Makefile`                                                                                       | fails on fixtures                      |
| T14.5.7 `workspace.dsl`: replace `sqs` and `ses` components by Kafka and SMTP                                                                          | `workspace.dsl`, `workspace.json`                                                                | `structurizr-architecture-sync`        |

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

Org: 3 days · P3 wave 3 · Depends on: S7.11, S14.1, S7.7 · Human-only: no · Traces: FR-58 · Repo req: US-FR-11

| Task                                                                                                                                                                                   | Files                                                                                         | Verify                                                     |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| T14.7.1 Thin chart over `vilna-service` (dependency pinned by version and digest in `Chart.lock`)                                                                                      | `deploy/chart/Chart.yaml`, `Chart.lock`, `templates/all.yaml`                                 | `helm template` passes admission fixtures                  |
| T14.7.2 Values and typed schema: web Rollout, resources, HPA bounds, probes `/healthz`, `/api/health`, env (non-secret), Secret refs, `frontendBaseUrl`, kafka topics, flags relay URL | `deploy/chart/values.yaml`, `values-{local,test,prod}.yaml`, `values.schema.json`             | missing key fails render                                   |
| T14.7.3 CORS from `frontendBaseUrl`: `CORS_ALLOW_ORIGIN` regex and `FRONTEND_BASE_URL`                                                                                                 | chart ConfigMap values, `config/packages/nelmio_cors.yaml` unchanged                          | `features/cors.feature` extended: unlisted origin rejected |
| T14.7.4 Route file generated from the OpenAPI spec and GraphQL endpoint; excludes `/metrics` and `/healthz`                                                                            | `deploy/routes/user-service.json`, `scripts/routes_check.py` (new), `Makefile` `routes-check` | check fails if a spec path is missing                      |
| T14.7.5 `deploy/Tiltfile` fragment: `docker_build` target `frankenphp_prod`, helm with `values-local.yaml`, port forwards                                                              | `deploy/Tiltfile`                                                                             | `tilt ci` in the local k3d (E10)                           |
| T14.7.6 Workflows `ci.yml`, `publish.yml` (paths-ignore `deploy/chart/release.yaml`), `promote.yml` calling the bootstrap reusable workflows; `release.yaml` is never edited by hand   | `.github/workflows/ci.yml`, `publish.yml`, `promote.yml`                                      | template-conformance check from E13 S13.4                  |
| T14.7.7 Chart tests                                                                                                                                                                    | `deploy/chart/tests/*.yaml` (helm-unittest), `Makefile` `chart-test`, `chart-lint` (new)      | green                                                      |
| T14.7.8 Sealed secret placeholders and README for sealing (values only; sealing is S14.10)                                                                                             | `deploy/chart/sealed/{test,prod}/README.md`                                                   | n/a                                                        |

AC: Given the chart, When rendered, Then it passes admission fixtures. Given a CORS origin not listed, When
a browser calls, Then it is rejected.

### S14.8 Workers and PreSync migrations

Org: 3 days · P3 wave 4 · Depends on: S14.7, S33.3 · Human-only: no · Traces: FR-58 · Repo req: US-FR-12

| Task                                                                                                                                                                        | Files                                                                           | Verify                             |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | ---------------------------------- |
| T14.8.1 Worker Deployments `worker-mail`, `worker-registrations`, `worker-events`, `worker-outbox` with fixed replicas, `--time-limit`, `--memory-limit`, termination grace | `deploy/chart/templates/workers.yaml`, values                                   | helm-unittest: one Deployment each |
| T14.8.2 Downstream-free liveness: heartbeat file touched by a Messenger worker listener; exec probe                                                                         | `src/Shared/Infrastructure/EventSubscriber/WorkerHeartbeatSubscriber.php` (new) | unit test                          |
| T14.8.3 PreSync Job `migrate` with expand-only enforcement; migration endpoint per `US-ADR-7`                                                                               | `deploy/chart/templates/job-migrate.yaml`                                       | render test; lint fixtures         |
| T14.8.4 Retire supervisord image stage and files after the chart exists                                                                                                     | `Dockerfile` (`app_workers`), `infrastructure/supervisor/**`                    | `make build`                       |
| T14.8.5 Contract-step rejection in review: `migration-lint` fails a drop or rename in a release that also needs the old column                                              | `scripts/migration_lint.py`                                                     | fixture                            |

AC: Given the chart, When rendered, Then each worker has its own Deployment. Given a contract migration in
the same release, When reviewed, Then it is rejected.

### S14.9 Behat and integration suites on PostgreSQL 19

Org: 2 days · P3 wave 7 · Depends on: S33.10 · Human-only: no · Traces: FR-58, FR-66 · Repo req: US-FR-13

| Task                                                                                   | Files                                                                                               | Verify                        |
| -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | ----------------------------- |
| T14.9.1 Service lists in make targets and workflows: `php database redis mailer kafka` | `Makefile`, `.github/workflows/{tests,E2Etests,infection,load-tests,memory-tests,schemathesis}.yml` | CI green                      |
| T14.9.2 Valkey image in compose (`REDIS_URL` unchanged)                                | `docker-compose.yml`                                                                                | cache and lockout tests green |
| T14.9.3 `no-legacy-store-check` extended to MongoDB, LocalStack, SQS                   | `Makefile`                                                                                          | fails on fixtures             |
| T14.9.4 Full `make ci` on PG 19 recorded                                               | PR                                                                                                  | green                         |

AC: Given CI, When it runs, Then all suites pass on PostgreSQL 19. Given a MongoDB reference in compose, When
CI runs, Then it fails.

### S14.10 Sealed application keys

Org: 1 day · P3 wave 4 · Depends on: S14.7, S1.9 · Human-only: yes (a maintainer seals) · Traces: FR-58, FR-73 · Repo req: US-FR-4, US-FR-14

| Task                                                                                                                          | Files                                                                    | Verify            |
| ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ----------------- |
| T14.10.1 Key inventory and sealing runbook (JWT pair, OAuth pair and encryption key, passphrase, 2FA key, `APP_SECRET`, SMTP) | `docs/operational.md`                                                    | reviewed          |
| T14.10.2 Fingerprint check: under A1-false, `KEY_FINGERPRINTS` must match the mounted keys or the process stops               | `src/Internal/HealthCheck/...KeyMaterialCheckSubscriber` plus boot check | unit test         |
| T14.10.3 Two-pod validation test: token issued by kernel A validates on kernel B with the same key files                      | `tests/Integration/Auth/TwoInstanceTokenValidationTest.php`              | green             |
| T14.10.4 Human step: sealing per environment                                                                                  | `deploy/chart/sealed/{test,prod}/*.yaml`                                 | maintainer record |

AC: Given sealed keys, When two pods validate a token issued by one, Then it validates. Given a regenerated
key under A1-false, When detected, Then the process stops.

### S14.11 A1-false dump, import and switch rehearsal

Org: 5 days · P3 wave 7 · Depends on: S33.12, S14.10 · Human-only: yes · Traces: FR-73 · Repo req: US-FR-15 · Conditional on A1-false

| Task                                                                                                                                                     | Files                            | Verify                    |
| -------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ------------------------- |
| T14.11.1 Runbook: snapshot, freeze at the gateway route, drain queues to 0, review DLQs, dump, import Job, dual-read, replay outbox, switch, lift freeze | `docs/data-migration-runbook.md` | reviewed                  |
| T14.11.2 Timed rehearsal on a restored snapshot copy in test with a stopwatch log                                                                        | rehearsal record on #573         | freeze 15 minutes or less |
| T14.11.3 Rollback path: route back and old store authoritative                                                                                           | runbook                          | exercised                 |

AC: Given a restored snapshot copy, When the rehearsal runs, Then counts and checksums match and the freeze
is recorded. Given a freeze over 15 minutes, When measured, Then the route is rolled back and the plan is
revised.

### S14.12 Exposure ladder rehearsal

Org: 2 days · P3 wave 4 · Depends on: S14.6, S9.10, S16.11 · Human-only: no · Traces: FR-75 · Repo req: US-FR-16

| Task                                                                                                             | Files                                 | Verify                  |
| ---------------------------------------------------------------------------------------------------------------- | ------------------------------------- | ----------------------- |
| T14.12.1 Flag `user-service.k8s-exposure` with QA cohort rule and scheduled steps 1, 5, 25, 50, 100, default off | `deploy/flags/test.yaml`, `prod.yaml` | `make flags-lint`       |
| T14.12.2 Rehearsal checklist and evidence capture (flag at QA, 0, 100; callers crm and website evaluate)         | `docs/operational.md`                 | record attached to #573 |

AC: Given the flag at QA, When callers evaluate, Then only the QA cohort calls the route. Given the flag set
to 0, When callers evaluate, Then the route is disabled for them.

### S14.13 Dark promotion, budgets and egress tests

Org: 3 days · P3 wave 8 · Depends on: S14.8, S14.9, S14.12, S4.9 · Human-only: no · Traces: NFR-21, FR-75 · Repo req: US-FR-17 (contributes to US-FR-11)

| Task                                                                                                                                                                                                                                                                                            | Files                                                              | Verify                                       |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | -------------------------------------------- |
| T14.13.1 k6 scenarios against the cluster with PG (reuse `tests/Load/**` scenarios) and soak                                                                                                                                                                                                    | `tests/Load/**`, `Makefile` `load-tests`, `memory-load-soak-tests` | within budget                                |
| T14.13.2 p95 budget alert values after P2 capacity data                                                                                                                                                                                                                                         | `deploy/chart/values-prod.yaml` (`PrometheusRule`)                 | helm-unittest                                |
| T14.13.3 Positive egress tests under enforced NetworkPolicy: Pooler, Valkey, Kafka, SMTP 587, OAuth provider hosts, relay                                                                                                                                                                       | `scripts/egress_tests.py` (new), `Makefile` `egress-test`          | all destinations reachable, one denied probe |
| T14.13.4 **[protected]** retire ECR publishing after the first GHCR publish: `.github/workflows/publish-poc-images.yml`, `scripts/poc_image_publisher.py`, `scripts/poc_release_manifest.py`, `.github/deploy.md`, `docs/poc-image-publishing.md`, `make test-poc-publisher` and its Bats tests | listed files                                                       | `no-aws-check` clean for workflows           |
| T14.13.5 Dark promotion record: QA cohort works, others see nothing                                                                                                                                                                                                                             | record on #573                                                     | recorded                                     |

AC: Given prod, When promoted dark, Then the QA cohort works and others see nothing. Given memory above
budget, When the soak ends, Then promotion is blocked.

## Section 4. Wave order and critical path for this repository

| Phase and wave | Stories                                           |
| -------------- | ------------------------------------------------- |
| P0 wave 1      | S21.1                                             |
| P0 wave 2      | S21.2, S21.3, S28.2                               |
| P0 wave 4      | S21.5                                             |
| P3 wave 1      | S33.1                                             |
| P3 wave 2      | S33.2, S14.1                                      |
| P3 wave 3      | S33.3, S14.2, S14.4, S14.6, S14.7                 |
| P3 wave 4      | S33.4, S33.6, S33.7, S14.3, S14.8, S14.10, S14.12 |
| P3 wave 5      | S33.5, S33.8, S33.9, S33.11, S14.5                |
| P3 wave 6      | S33.10, S33.12                                    |
| P3 wave 7      | S14.9, S14.11                                     |
| P3 wave 8      | S14.13                                            |

Critical path inside the repository: S33.1 (5) then S33.2 (3), S33.3 (5), S33.4 (5), S33.5 (5), S33.10 (3),
S14.9 (2), S14.13 (3) = 31 engineer-days. The org P3 critical path is 32 engineer-days because it ends with
the bootstrap-infrastructure exit review S0.11 (1 day); the user-service part of it is the same 31 days.

Effective waves after the repo-level extra dependencies (S33.3 before S14.2, S33.4 before S14.3, S14.7 before
the chart parts of S33.7 and S33.12): S14.2 starts in late wave 3 once S33.3 merges, S14.3 moves to wave 5,
S14.5 to wave 6. None is on the critical path (S14.5 ends on day 26 of 31).

Independence for `/sdlc-implement`: two stories are independent when neither appears in the other's
dependency closure (org plus repo-level edges). Within one wave this holds for every pair except S33.4 and
S14.3 (wave 4 in the org table) and S33.3 and S14.2 (wave 3); each such pair is dependent and runs in
order. Pull requests are still finished one at a time (repository rule), so independence only decides the
order in which work may start, not parallel pushes.

Human-only stories: S33.12, S14.10, S14.11, and the protected-config and ECR retirement tasks that go to a
maintainer (T14.4.8, T14.5.5, T14.6.4, T14.13.4).

## Section 5. Estimate reconciliation (finding F5)

| Item                                | Org value                                                                         | Repo view                                                                                                                                                                                                                                                                                       |
| ----------------------------------- | --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E33 total                           | 43 engineer-days in `epics.md`; "3 to 4 engineer-weeks" in strategy 5.4 and FR-65 | S33.1 to S33.10 alone sum to 35 days (7 weeks); S33.11 and S33.12 add 8 for the A1-false tooling. The strategy figure only fits if the tooling and the test rewrite are excluded                                                                                                                |
| Test rewrite load                   | not itemised                                                                      | 60 files reference ODM or MongoDB: 12 repository unit tests, 5 adapter unit tests, 9 type unit tests, 6 backfill tests (deleted), 3 integration, 5 Behat contexts plus kernel, 3 features, 1 Bats, 1 memory test case, 1 config test, with 100 percent line coverage and MSI 100 required       |
| E14 total                           | 39 engineer-days                                                                  | consistent with the 13 stories; S14.3 (5) and S14.11 (5) carry the largest uncertainty                                                                                                                                                                                                          |
| User-service total including slices | 95 engineer-days                                                                  | S21.6 must confirm or correct E33 and decide scope or schedule if it grows beyond the 17 to 20 week plan                                                                                                                                                                                        |
| Reconciliation record               | org readiness IR-17 (MAJOR, accepted with condition)                              | The org already records the same gap: S33.1 to S33.10 total 35 days against 15 to 20, accepted on the condition that S21.6 reconciles the sizes and S0.7 informs the product owner. This bundle adds no scope; 43 stays the planning number, 3 to 4 weeks stays the strategy figure until S21.6 |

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
- [ ] S28.2 PHP OpenFeature provider (slice, P0)

### VilnaCRM-Org/user-service#572 E33 Move user-service from Doctrine ODM to Doctrine ORM on PostgreSQL

- [ ] S33.1 Behaviour-pinning tests before the move
- [ ] S33.2 Schema design and conventions
- [ ] S33.3 Entities and expand-only migrations
- [ ] S33.4 Seven repositories ported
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

## Appendix A. Behaviour matrix pinned by S33.1

| ID  | Behaviour                                                                                                                                                                                                                                                                                                                   | Source                                                                                                    |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| B1  | duplicate e-mail on save raises `DuplicateEmailException`, case and whitespace insensitive                                                                                                                                                                                                                                  | `MongoDBUserRepository::save`                                                                             |
| B2  | `findByEmail` matches the stored e-mail exactly; `findByEmailCaseInsensitive` trims and lower-cases                                                                                                                                                                                                                         | same                                                                                                      |
| B3  | `findByEmails` returns each match once for unique normalized candidates                                                                                                                                                                                                                                                     | same                                                                                                      |
| B4  | batch save flushes per `USER_INSERT_BATCH_SIZE`; a duplicate in a batch raises the exception and the repository stays usable                                                                                                                                                                                                | same                                                                                                      |
| B5  | `markAsRotatedIfActive`: true once; false when rotated, revoked or expired                                                                                                                                                                                                                                                  | `MongoDBAuthRefreshTokenRepository`                                                                       |
| B6  | `markGraceUsedIfEligible`: true once inside the window; false outside, reused, revoked or expired                                                                                                                                                                                                                           | same                                                                                                      |
| B7  | `revokeBySessionId` revokes only unrevoked tokens and managed objects are not stale afterwards                                                                                                                                                                                                                              | same                                                                                                      |
| B8  | `revokeOtherActiveByUserId` skips the current session and returns the modified count                                                                                                                                                                                                                                        | `MongoDBAuthSessionRepository`                                                                            |
| B9  | `markAsUsedIfUnused` once; `countUnusedByUserId`; `deleteByUserId` returns the count                                                                                                                                                                                                                                        | `MongoDBRecoveryCodeRepository`                                                                           |
| B10 | `consumeIfActive`: single use; `expiresAt == now` is still active                                                                                                                                                                                                                                                           | `MongoDBPendingTwoFactorRepository`                                                                       |
| B11 | reset token lookup by SHA-256 of the plain token; `findByUserID` newest first; `saveBatch`; `deleteAll`                                                                                                                                                                                                                     | `MongoDBPasswordResetTokenRepository`                                                                     |
| B12 | social identity lookups; unique (provider, providerId) and (userId, provider)                                                                                                                                                                                                                                               | `MongoDBSocialIdentityRepository`                                                                         |
| B13 | access token persisted only when `persist_access_token`; `find` null otherwise; `clearExpired` unlinks refresh tokens and returns the count                                                                                                                                                                                 | `AccessTokenManager`                                                                                      |
| B14 | refresh token `clearExpired` count; a revoked token is rejected on reuse                                                                                                                                                                                                                                                    | `RefreshTokenManager`                                                                                     |
| B15 | authorization code save then refresh; `clearExpired`                                                                                                                                                                                                                                                                        | `AuthorizationCodeManager`                                                                                |
| B16 | client save dispatches `PreSaveClientEvent`; `list` is all-of on grants, redirect URIs, scopes; null filter lists all; `remove`                                                                                                                                                                                             | `ClientManager`                                                                                           |
| B17 | `CredentialsRevoker` by user and by client revokes access tokens, codes and refresh tokens; unknown client is a no-op                                                                                                                                                                                                       | `CredentialsRevoker`                                                                                      |
| B18 | custom types round trip; null becomes empty list; non-array rejected; invalid UUID rejected; provider accepts string or value object                                                                                                                                                                                        | `DoctrineType/*`                                                                                          |
| B19 | removal of a client with tokens: observed behaviour of its tokens (to be observed, F6); a different ORM outcome needs OQ-7 approval (F14)                                                                                                                                                                                   | `ClientManager::remove`                                                                                   |
| B20 | pending 2FA fields round trip including `failedAttempts` and `rememberMe`; default TTL 5 minutes                                                                                                                                                                                                                            | `PendingTwoFactor`                                                                                        |
| B21 | user fields round trip including nullable `twoFactorSecret` and 64-bit `lastAcceptedTotpTimestep`                                                                                                                                                                                                                           | `User`                                                                                                    |
| B22 | timestamps round trip in UTC at millisecond precision                                                                                                                                                                                                                                                                       | all date fields                                                                                           |
| B23 | lookup by a non-UUID user id returns "not found", not a server error (to be observed)                                                                                                                                                                                                                                       | `DomainUuidType`                                                                                          |
| B24 | after bulk writes the next read returns fresh state                                                                                                                                                                                                                                                                         | repositories with `clear(Class)`                                                                          |
| B25 | identity map after guards: `markAsUsedIfUnused` updates an already-managed `RecoveryCode`; `markAsRotatedIfActive`, `markGraceUsedIfEligible` and `consumeIfActive` leave managed instances untouched                                                                                                                       | `MongoDBRecoveryCodeRepository::syncManagedRecoveryCodeUsage`, refresh-token and pending-2FA repositories |
| B26 | multi-row reads with no explicit sort (`AuthSession` and `RecoveryCode` `findByUserId`, refresh tokens by session, `ClientManager::list`, `findByEmails`): pinned as set equality; if a caller or API response depends on today's natural (insertion) order, S33.4 adds an explicit `ORDER BY` and the test pins that order | the five readers named                                                                                    |
