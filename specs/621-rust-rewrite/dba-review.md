# DBA review of the PostgreSQL layer (#621)

A database administrator's review of the Rust user-service: the connection path, the schema, the 76 hot statements, the write-heavy tables, the server settings and the migrations. It records what was measured, what was changed in this branch, and what is left to other owners.

## Scope and method

- **Environment.** PostgreSQL 19.0 (`postgres:19-alpine`) and PgBouncer 1.26.2 in the compose stack, on x86_64. `shared_buffers` 128MB, `work_mem` 4MB, `effective_cache_size` 4GB, `jit` off. The plans also show `random_page_cost` 1.1 and `effective_io_concurrency` 200. **Every number in this report comes from PostgreSQL 19.0 unless the line says otherwise**; no other PostgreSQL version was measured.
- **Production is not measured.** The repository ships no CloudNativePG `Cluster` or `Pooler` manifest. Every statement about production limits is an assumption about CloudNativePG defaults (marked *assumed*) or a requirement written into [`docs/operations.md`](../../docs/operations.md#postgresql).
- **Data.** A seeded database: 1M users, 5M password-reset tokens (95% used, about 97% expired), 1M sessions, 1.5M refresh tokens, 500k outbox rows (1% unsent), 800k mail deliveries (0.5% pending, 1% failed), 1M processed messages, 1M OAuth access and refresh tokens, and smaller tables. `VACUUM ANALYZE` ran after seeding. The expired fractions are as high as in a reaper outage, so the reaper timings are pessimistic.
- **Plans.** `EXPLAIN (ANALYZE, BUFFERS)` on each statement prepared with PG-typed parameters as sqlx declares them, in two modes. *Custom* is what the service did when the plans were taken: `statement_cache_capacity(0)` made every call an unnamed prepared statement, so the planner saw the bound values. That setting is unsafe through transaction-mode PgBouncer (see H7); the pool now keeps its statement cache, so the *generic* column is the one that matters for what runs. *Generic* (`plan_cache_mode = force_generic_plan`) is what a statement cache would produce, for example with PgBouncer protocol-level prepared statements. Writes ran inside a rolled-back transaction.
- **Where the numbers are.** Two sets of figures exist for the token-hash and uuid fixes. The first is the 76-statement run (Appendix A), where the rewrite used `::char(64)` as a quick test. The second ran on the shipped SQL (`::bpchar`, the CASE-guarded uuid) and is quoted in the commit messages of `b0c7dbc3` and `e4306809`. The two sets agree to within normal run-to-run variation; the findings table quotes the shipped figures where they exist.
- **Two figures quoted elsewhere, and where they were measured.** (1) Revoke-by-user, `OR` of a session subquery and the user id: 6.7 ms at 56k refresh tokens, 0.47 ms after the `UNION` rewrite of `159da608`. This is the figure of the delete stress run (the costliest statement of that run) quoted in the commit message of `159da608`; it is a different data set from the 1.5M-token seeded database of the 76-statement run (279 → 5.4 ms, Appendix A), and neither set was re-measured on the merged statements. (2) The prepared-statement burst: with `statement_cache_capacity(0)`, 486 of 1,280 rounds of the burst test failed (`08P01` or `26000`) through the compose PgBouncer 1.26.2 in transaction mode; with the cache on (default 100), 0 of the rounds failed. It is the burst test of `ebbb34f4`, `a_burst_of_clients_with_differing_parameter_counts_meets_no_prepared_statement_error`, run in the pooler suite (`make integration-tests-pooler`); the 40-client burst of finding H7 is the same experiment.
- **Single runs.** Each figure is one run on a container whose data is mostly in the OS cache. Cold first-touch figures are higher, which is why some "after" values read 0.9 ms where the warm value is 0.1 ms.
- **Evidence files** (`dba_bench` working files of the review session, not committed): `summary_before.txt` and `summary_after.txt` (one line per statement), `evidence/01-char-hash-bpchar-cast.txt`, `evidence/02-users-id-uuid-compare.txt`, `evidence/04-mail-failed-index-and-storage-params.txt`, and the experiment scripts for HOT, reaper timing, outbox write cost and the migration lock pattern.
- **Not verified.** Wire traces of sqlx (the parameter type is inferred from its `String` to `text` mapping and from the comment in `refresh_tokens.rs`), the production pooler, named prepared statements through the production pooler (the compose pooler is covered by `make integration-tests-pooler`, burst test included, see H7), the down migrations in production, and the outbox relay hold time under a Kafka stall (no broker in the bench).

## Executive summary

The schema is sound: timestamps are `timestamptz`, ids are UUIDv7, statuses carry `CHECK` constraints, every guard is a single conditional statement, and every per-user table has a `user_id`-leading index. The problems were in how statements meet the types, and in the connection path.

1. **One critical defect, fixed.** Token-hash lookups bound `text` against `CHAR(64)` columns, so the primary key could not serve them. A public password-reset endpoint cost a 0.5 s parallel scan of a 750 MB table per guessed token, and the mail relay paid 2.8 s per password-reset mail. After the fix, 0.03 to 0.3 ms. The last call site (`confirmations.rs`) was fixed in f3e17796 and arrived with the merge.
2. **`users.id::text = …` scanned the whole users table** on sign-out-all and in four currency joins (84 to 115 ms at 1M rows). Fixed with a guarded uuid comparison that keeps the old semantics for malformed ids.
3. **The connection path had no budget.** Defaults of ten connections per role reach about 150 clients against an assumed `max_client_conn` of 100. The chart now sets a pool size per role (71 clients in steady state, 96 on a rollout, since aa0857a5 raised the mail relay to 10; first 64 and 82), and the compose pooler fails a saturated queue after 5 s instead of 120 s.
4. **Churn tables had no fillfactor and the default autovacuum.** Mail claims and refresh-token rotations were 0% HOT; at fillfactor 85 they are 87% and 78%. Autovacuum no longer waits for a fifth of a 5M-row table (1M dead tuples) to die.
5. **Partitioning is not warranted** at the measured scale, and BRIN on the outbox was tried and rejected (reaper batch 1.3 ms to 71 ms).
6. **Five indexes look redundant or unused** (about 285 MB at seeded volume). They are not dropped here because `make migration-lint` is expand-only; the drop is gated on production index statistics (see [Contract-phase follow-up](#contract-phase-follow-up)).
7. **Since the review:** the mail lease sweep is throttled and account removal deletes the `oauth2_family_generations` rows. **Open for owners:** the outbox relay that holds a transaction across the Kafka publish (the owner has decided on a leased claim; see [the relay section](#outbox-relay-leased-claim-owner-decision-of-2026-12-20-relayed-by-the-orchestrator)).

## Findings by severity

Owner column: **this session** means a commit of this branch; **pool & delete owner** is shorthand for "routed to pool & delete owner"; **owner decision** means a maintainer must choose. Times are execution milliseconds, custom plan unless stated, PostgreSQL 19.0.

| ID | Severity | Finding | Evidence (before → after, plan) | Fix or recommendation | Commit or owner |
| --- | --- | --- | --- | --- | --- |
| C1 | Critical | Token-hash lookups bind `text` against `CHAR(64)`; the PK or unique index cannot serve `char_col::text = $1` | password-reset find 542 → 0.031 (Parallel Seq Scan of 5M rows → `password_reset_tokens_pkey`); consume 347 → 0.048; email-change take 20.6 → 0.059; refresh find (no cast) 266 → 0.051; confirmation find 25.6 → 0.071 | Bind `$1::bpchar`. `::char(64)` would truncate a 65-character hash to 64 and match; `::bpchar` does not (regression tests added) | b0c7dbc3 (this session); `confirmations.rs` fixed: f3e17796 (`$1::bpchar` in `BY_HASH`, the consume `DELETE` and the `UPDATE`), 239a1c3e (65-character hash matches no lookup) |
| C1b | Critical | The same trap inside the mail relay's currency check, once per mail | password-reset currency join 2,825 → 0.12; email-change currency join 2,006 → 0.34 (nested loop over `users_pkey` → pkey lookup, seeded 1M users) | As C1, plus H1 | b0c7dbc3, e4306809 (this session) |
| H1 | High | `users.id::text = <varchar or $1>` casts the PK of 1M rows | sign-out user lookup 115 → 0.054 (Parallel Seq Scan → `users_pkey`); password-reset currency 14.9 → 0.17; email-change cancel currency 81.6 → 0.11 | `users.id = (CASE WHEN <text> ~ '<canonical uuid>' THEN <text>::uuid END)`: identical behaviour for malformed values, no `22P02` | e4306809 (this session) |
| H2 | High | `OR` of an indexed column and `IN (subquery)` in revoke-by-user forces a seq scan | session revoke-by-user 279 → 5.4 (seq scan of 1.5M refresh tokens → index); OAuth user refresh revoke 147 → 1.1; user+client 104 → 0.31. Client-wide revoke 1,158 → 3,178: do not rewrite | `UNION` of two index-served selects inside `IN` (the rewrite is in the findings; client-wide revocation should be batched instead) | fixed: 159da608 (`sessions.rs` and `credentials_revoker.rs` use the `UNION` form; client-wide revocation left as it was then; it is batched now, see the recommendations) |
| H3 | High | Outbox relay holds a transaction with `FOR UPDATE` across the Kafka publish: a stall pins the xmin horizon and blocks vacuum | Static before the fix. After: no idle-in-transaction backend, `backend_xid`/`backend_xmin` NULL during an 18 s broker stall; claim 4.2 ms, selection 3.7 → 0.57 ms | Leased claim (owner decision of 2026-12-20); see the relay section | fixed: 804ceaeb |
| H4 | High (assumed) | The production Pooler may drop the `options` startup parameter and leave `statement_timeout` at 0 | Compose honours it (`SHOW statement_timeout` = 1500ms through the pooler); the prod Pooler is not in the repository | Pooler parameters and the deploy smoke check in `docs/operations.md` | documented, ab97e197 (this session); platform owner must apply |
| H5 | High | No connection budget: defaults of 10 per role against an assumed `max_client_conn` 100 | 110 clients steady, 150 on a rollout surge (assumed CloudNativePG defaults); now 71 and 96 (64 and 82 before aa0857a5) | `database.maxConnections` per role in the chart, Pooler sizing in the docs | 24ea70fe, ab97e197 (this session) |
| H6 | High | `lock_timeout` and `idle_in_transaction_session_timeout` are set nowhere; `options` carried them to the compose pooler as `FATAL: unsupported startup parameter` | Live on PgBouncer 1.26.2 before the change | Pooler tracks them now in compose; server backstop documented; the pool sends `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout` as startup options. **Fixed in code, open as a deployment prerequisite:** the production Pooler is outside this repository, and until its `track_extra_parameters` lists all three (or an equivalent), PgBouncer refuses every connection with `unsupported startup parameter in options` | 24cf3a5f (this session); pool: 10f36a8f (fixed in code); **prerequisite open** until the platform owner applies the Pooler parameters and the smoke check of `docs/operations.md` passes |
| H7 | High | Statement cache 0 behind PgBouncer in transaction mode: sqlx sends unnamed prepared statements that the pooler does not track, so a burst of clients meets `08P01` ("bind message supplies N parameters, but prepared statement \"\" requires M") and `26000` ("unnamed prepared statement does not exist") | Found during this review. 40-client burst with capacity 0: both errors; with the cache on (default 100, named statements, PgBouncer 1.26.2 `max_prepared_statements`): 0 errors. The burst test through the compose pooler with capacity 0: 486 errors in 1,280 rounds | Cache re-enabled (58d35cd2); `DATABASE_STATEMENT_CACHE_CAPACITY=0` is a configuration error for a URL that goes through the pooler, at startup and in `service check-config` (ec7f804c); burst test `a_burst_of_clients_with_differing_parameter_counts_meets_no_prepared_statement_error` in the pooler suite (ebbb34f4); deploy requirement in `docs/operations.md`: PgBouncer 1.21 or later and `max_prepared_statements` at least the capacity | fixed (this session) |
| M1 | Medium | Mail lease-expiry sweep runs before every claim and costs O(pending) | 27.1 (cold) / 7.1 generic at 4k pending; 0.13 with a lease index that turns claims non-HOT | Throttle the sweep (at most once per 10 s); no index | fixed before this follow-up: `take` sweeps at most once per `LEASE_SWEEP_INTERVAL` (10 s) through `SweepThrottle`, guarded by `the_lease_sweep_runs_once_per_interval_and_an_exhausted_row_is_never_claimed_again` |
| M2 | Medium | `backlog_mail_failed` seq-scans `mail_deliveries` on every probe | 41.9 / 35.9 (custom / generic, 800k rows) → 0.64 / 0.96 (index-only scan, 264 kB partial index); the 76-statement run saw 66 / 88 → 1.2 | `CREATE INDEX CONCURRENTLY mail_deliveries_failed_idx … WHERE status = 'failed'` | 4e445076 (this session) |
| M3 | Medium | `deleteUser` mail cleanup seq-scans `outbox_messages` on `record_key` | 100 → 0.31 with an index, but outbox INSERT +52% (5.7 → 8.7 s) and relay UPDATE +66% | Index rejected. Accept about 100 ms per deleteUser below about 5M outbox rows; beyond that, store the key on `mail_deliveries` | fixed by the second option: 33768c9f (`mail_deliveries.record_key` and its partial index, the lookup of a deleted user's mail), 6c0aedc3 (every writer keys its delivery and the user's mail is removed in one transaction) |
| M4 | Medium | Five redundant or unused indexes, about 285 MB | See the contract-phase section | `DROP INDEX CONCURRENTLY` in a contract-phase migration after production proof | owner decision |
| M5 | Medium | No fillfactor on UPDATE-heavy tables, so no HOT updates; default autovacuum waits for 20% dead | HOT: mail claims and renews 0% → 87%, refresh rotation 0% → 78% (fillfactor 85) | Migration `20271221000100` | 4e445076 (this session) |
| M6 | Medium | N+1 inserts in `outbox::append`, `MailOutbox::append` and the user batch | 0.1 to 0.6 ms per row insert; 300 to 500 round trips for a 100-user batch | `INSERT … SELECT FROM UNNEST(…)` | owner decision (shared write paths) |
| M7 | Medium | `user_id VARCHAR(255)` holding uuid text in 10 tables; `CHAR(64)` hex hashes | 37 bytes against 16; 65 against 33 | Do not migrate; new tables use `uuid` and `bytea` | owner decision |
| M8 | Medium | Migration `20271201000000` held `ACCESS EXCLUSIVE` through a backfill and two index builds | about 19 s at 1M rows (UPDATE 16.6 s + index builds 2.2 s), all reads and writes blocked | Convention below: expand, batch backfill, `CONCURRENTLY` one per file | lesson, no code change |
| M9 | Medium | `ensure_direct_url` accepts a host such as `user-service-pooler` (first DNS label must equal `pooler` or `pgbouncer`) | Code review, `migrator.rs` | Reject any label containing `pooler` or `pgbouncer`, and port 6432; read `DATABASE_MIGRATION_URL` in `docker-compose.prod.yml` | fixed: `goes_through_pooler` refuses any label with `pooler` or `pgbouncer` and port 6432, and `docker-compose.prod.yml` reads `DATABASE_MIGRATION_URL` |
| M10 | Medium | The compose `migrate` service runs under the 5 s default statement timeout and a pool of 10 | Code review, `docker-compose.yml` `migrate` | `DATABASE_STATEMENT_TIMEOUT` 60s and `DATABASE_MAX_CONNECTIONS` 1 in compose | fixed (#621 follow-up): the compose `migrate` service sets a 60 s statement timeout (overridable) and one connection |
| L1 | Low | FK `ON DELETE SET NULL` makes the OAuth access-token reaper slow | 23, 69 and 321 ms per 1000-row batch | None; vacuum settings cover the refresh table | no action |
| L2 | Low (dormant) | The partial unique index `WHERE normalized_email <> ''` cannot be proven in a generic plan | `users_by_any_case` 0.54 custom → 72 generic (Parallel Seq Scan of 1M users); `users_address_taken` 0.14 → 58 | Add `AND normalized_email <> ''` to the two statements before the statement cache is enabled | fixed: `AND normalized_email <> ''` is in `by_any_case` and `address_taken_on` (`users.rs`), so the partial index is provable in a generic plan; the measured generic-plan figures above are from before the change and were not re-measured |
| L3 | Low | `mail_deliveries.id` is `gen_random_uuid()` (v4), random-order inserts into a 32 MB pkey | n/a | `uuidv7()` (available since PostgreSQL 18) in the INSERT, no migration | owner decision |
| L4 | Low | `oauth2_family_generations` has no retention | 200k rows = 30 MB, one row per user and client, never deleted | See section 4 | fixed (#621 follow-up) for account removal: `deleteUser` and the unconfirmed-account reaper delete the rows of the user; no age rule for live users |
| L5 | Low | `passkey_challenges::purge_expired` is an unbounded `DELETE` with no non-test caller | 148 ms for 200k rows in one statement | Delete the method or batch it | owner decision |
| L6 | Low | No `CHECK` constraints on `users`; sign-in does two email queries | n/a | See section 2 | owner decision |
| L7 | Low | `application_name` unset; sqlx lifecycle left at defaults | Every pod appears as `sqlx` in `pg_stat_activity` | See Routed items | fixed: 10f36a8f (`application_name` `user-service-<role>`), 58d35cd2 and 10f36a8f (`idle_timeout`, `max_lifetime`, statement cache) |

## 1. Connection path

### One pool builder

Every role calls `connect_lazy` in `crates/shared/infrastructure/src/persistence/pool.rs`. It sets the statement cache, the three timeouts as startup options, the pool bounds and lifecycle, and the `application_name`; the values are in the table below. The pool starts lazily, so the service starts while the database is down.

**One pool per process (correction).** The several `connect_lazy` call sites in the web wiring do not mean several pools per pod. Production already used one pool per process: the other `connect_lazy` calls in the web wiring were `None` fallbacks that only test wiring reached, and the measured peak was 6 sockets with `DATABASE_MAX_CONNECTIONS=6`, before and after the change. `ef4e6b2e` removed the fallbacks (the pool is a required field of `Adapters`), and the guard test `bootstrap::tests::each_process_role_builds_exactly_one_pool` fails when a role builds a second pool, so the regression cannot return unnoticed.

| Role (subcommand) | Pool built in | `DATABASE_MAX_CONNECTIONS` (chart `database.maxConnections`) |
| --- | --- | --- |
| web (`serve`) | `bootstrap.rs`, one shared pool | 8 (`web`) |
| outbox relay (`outbox-relay`) | `command/outbox_relay.rs` | 3 (`outboxRelay`) |
| mail relay (`mail-relay`) | `command/mail_relay.rs` | 10 (`mailRelay`; 3 until aa0857a5, which fitted the pool to the relay's 8 deliveries in flight) |
| events consumer (`consume`) | `command/consume.rs` | 4 (`events`) |
| reaper (`reap`, CronJob every 5 minutes, overlap forbidden) | `command/reap.rs` | 2 (`reap`) |
| `migrate` | `command/migrate.rs`, uses one connection | 1 (`migrate`) |

The sizes are `database.maxConnections` in `deploy/helm/user-service/values.yaml` (commit 24ea70fe); without them every role would default to 10. Every other pool setting is the same for all six roles, because the chart sets none of them. The values come from the code: the defaults are in `crates/service/src/config.rs` (`database`, `pool_sizes`, `connection_lifetimes`, `server_timeouts`, `statement_timeout`) and `crates/shared/infrastructure/src/persistence/pool.rs` (the `DEFAULT_*` constants), and each is set by the variable in the second column.

| Setting | Variable | Default | Source |
| --- | --- | --- | --- |
| Minimum connections | `DATABASE_MIN_CONNECTIONS` | 0 (range 0 to 100, never above the maximum) | `config.rs`, `pool_sizes` |
| Maximum connections | `DATABASE_MAX_CONNECTIONS` | 10 (range 1 to 100); the chart overrides it per role, see above | `config.rs`, `pool_sizes`; `values.yaml` |
| Acquire timeout | `DATABASE_ACQUIRE_TIMEOUT` | 2 s | `config.rs`, `database` |
| Idle timeout | `DATABASE_IDLE_TIMEOUT` | 5 min (range 1 s to 24 h) | `pool.rs`, `DEFAULT_IDLE_TIMEOUT` |
| Maximum lifetime | `DATABASE_MAX_LIFETIME` | 30 min (range 1 s to 24 h) | `pool.rs`, `DEFAULT_MAX_LIFETIME` |
| Test before acquire | `DATABASE_TEST_BEFORE_ACQUIRE` | `true`: one liveness round trip per acquisition of an idle connection | `config.rs`, `database` |
| Statement cache | `DATABASE_STATEMENT_CACHE_CAPACITY` | 100 per connection (range 0 to 1000; 0 is refused behind the pooler) | `pool.rs`, `DEFAULT_STATEMENT_CACHE_CAPACITY` |
| `statement_timeout` | `DATABASE_STATEMENT_TIMEOUT` | 5 s (1 ms to 24 d) | `config.rs`, `statement_timeout` |
| `lock_timeout` | `DATABASE_LOCK_TIMEOUT` | 5 s (1 ms to 24 d) | `pool.rs`, `DEFAULT_LOCK_TIMEOUT` |
| `idle_in_transaction_session_timeout` | `DATABASE_IDLE_IN_TRANSACTION_TIMEOUT` | 30 s (1 ms to 24 d) | `pool.rs`, `DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT` |
| `application_name` | none | `user-service-<role>` (`web`, `outbox-relay`, `mail-relay`, `events`, `reap`, `migrate`) | `pool.rs`, `connect_lazy_as` |

These are not the sqlx defaults. sqlx would use an idle timeout of 10 minutes, a maximum lifetime of 30 minutes, a liveness check on every acquire and no minimum; this service sets the idle timeout to 5 minutes (`DEFAULT_IDLE_TIMEOUT`, 58d35cd2, 10f36a8f) and keeps the other defaults.

### Timeouts, application name, TLS

- **`statement_timeout`** is sent as a startup option, not `SET`, so it is pooler-safe and the same for every connection.
- **`lock_timeout` and `idle_in_transaction_session_timeout`** are sent as startup options since 10f36a8f (defaults 5s and 30s). The compose pooler tracks them (24cf3a5f); the production Pooler must track them too (`track_extra_parameters` lists `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`) or PgBouncer refuses every connection with `unsupported startup parameter in options`. **This is a deployment prerequisite and it stays open** until the platform's Pooler carries the parameters and the smoke check of `docs/operations.md` shows the three values through the Pooler; the code side is done, the repository cannot close the platform side. The server settings in [`docs/operations.md`](../../docs/operations.md#server-parameters-cloudnativepg-postgresqlparameters) (`idle_in_transaction_session_timeout` 60s) are the backstop, and `ALTER ROLE app SET lock_timeout = '5s'` bounds a lock wait of the application login.
- **`application_name`** is `user-service-<role>` since 10f36a8f. It passes through PgBouncer (verified live), so every pod can be told apart in `pg_stat_activity` and `SHOW CLIENTS`.
- **TLS** is by URL `sslmode` only. Production refuses a `DATABASE_URL` without `require`, `verify-ca` or `verify-full`; the migrate Job URL carries `sslmode` from `migrate.database.sslMode` (default `require`).

### PgBouncer

The compose pooler (`scripts/compose/pgbouncer/pgbouncer.ini`, PgBouncer 1.26.2) after 24cf3a5f:

| Setting | Value | Note |
| --- | --- | --- |
| `pool_mode` | `transaction` | |
| `max_client_conn`, `default_pool_size` | 200, 4 | sized for per-test databases |
| `server_idle_timeout` | 2 | closes the server connections of a finished test |
| `max_prepared_statements` | 100 | protocol-level prepared statements are tracked; production 200 per `docs/operations.md` |
| `ignore_startup_parameters` | `extra_float_digits` | must not list `options` |
| `track_extra_parameters` | `statement_timeout,lock_timeout,idle_in_transaction_session_timeout,plan_cache_mode` | `plan_cache_mode` added in 40601475 |
| `query_wait_timeout` | 5 | was the default 120 s, far above `HTTP_REQUEST_TIMEOUT` (10 s); a saturated pool now fails fast |

Verified live on the compose pooler: `-c statement_timeout=1500` is accepted and shown through the pooler; six plain clients on the same four-connection pool afterwards show 0, so the option does not leak between clients; `lock_timeout` and `idle_in_transaction_session_timeout` were refused before 24cf3a5f and are accepted after it.

### Migrations bypass the pooler

Migrations never run at `serve` start. The compose `migrate` service uses `database:5432` directly; the Helm Job builds `DATABASE_MIGRATION_URL` from the `<cluster>-app` Secret to the `-rw` service, and its template refuses a host that names a pooler. The Rust guard (`ensure_direct_url`) refuses a host with a DNS label that contains `pooler` or `pgbouncer`, and port 6432 (M9, fixed); `DATABASE_POOLED`, where it is set, overrides that guess. The reason for a direct URL is the advisory lock the migrator holds for the whole run, which transaction mode cannot keep.

### Connection budget arithmetic

Pool sizes by role are in the table above; the full derivation and the required Pooler parameters are in [`docs/operations.md`](../../docs/operations.md#connection-budget).

| | Compose and CI | Production (assumed CloudNativePG defaults, three Pooler instances) |
| --- | --- | --- |
| Clients | up to 200 (`max_client_conn`); the largest test run is below it | before: web 6 × 10 (+10 surge) + outbox 2 × 10 + events 2 × 10 + reap 10 = 110 steady, 150 on surge. After: 48 + 3 + 10 + 8 + 2 = 71 steady, 56 + 6 + 20 + 12 + 2 = 96 on surge (superseded by aa0857a5: the first sizing, 48 + 3 + 3 + 8 + 2 = 64 steady and 82 on surge, gave the mail relay 3 connections for 8 deliveries in flight) |
| Limit on clients | 200 | `max_client_conn` 100 by default; the docs require 400 per instance |
| Server connections | 97 usable / 4 per (database, user) pair = 24 pairs at once; `server_idle_timeout` 2 keeps the count down | 3 instances × (`default_pool_size` 20 + `reserve_pool_size` 5) = 75; 75 + 3 reserved + about 10 (operator, exporter, replication) = 88, under `max_connections` 100; the docs set 150 for a restarting Pooler instance |

Two consequences. The wait for a server slot happens inside PgBouncer, where sqlx's 2 s `acquire_timeout` cannot see it, so `query_wait_timeout` is the real bound. And the number that matters is concurrency, not the connection count: 96 client slots share 75 server slots only when every role is busy.

## 2. Schema and indexes

**Types and constraints.** Timestamps are `timestamptz` everywhere (`schema_conventions.rs` enforces it). `users.id` is `uuid` and the application generates UUIDv7 (`Uuid::now_v7()`), good for index locality. Status columns are `TEXT` plus `CHECK`; the OAuth client secret has a digest `CHECK`. Single-statement conditional guards (`UPDATE … WHERE … RETURNING`) make correctness independent of the reaper.

**Foreign keys.** The only FK is `oauth2_refresh_tokens.access_token → oauth2_access_tokens ON DELETE SET NULL`, and it is indexed (asserted by `schema_conventions.rs`). Every other `user_id` is a logical reference by design, with a `user_id`-leading index. No FK-referencing index is missing. The consequence is that orphans are possible, so `deleteUser` must clean `confirmation_tokens`, `email_change_requests`, `password_reset_tokens` and `oauth2_family_generations` itself (routed).

**Type choices (M7).** `user_id VARCHAR(255)` holds uuid text in 10 tables while `users.id` is `uuid`: every cross-table join needs a cast (H1) and a row carries 37 bytes instead of 16. `CHAR(64)` hex hashes are 65 bytes against 33 for `bytea(32)`, and `bpchar` carries the comparison trap of C1. Recommendation: do not migrate existing tables (an `ALTER TYPE` on a big table takes `ACCESS EXCLUSIVE` and rewrites it); design new token tables with `bytea` hashes and `uuid` user ids.

**Email uniqueness and collation.** The code normalises with `normalize_email` (trim of six ASCII whitespace and NUL characters, then Rust `to_lowercase()`) and writes `normalized_email`; uniqueness is the partial unique index `uniq_users_normalized_email … WHERE normalized_email <> ''`. `citext` or `lower()` indexes are not needed: normalising in the application keeps Rust and database case folding from diverging and keeps the index a plain btree, independent of the database collation. Sign-in looks up the exact address first (`idx_users_email`, 0.5 ms) and the normalized one second. That is the only reason `idx_users_email` (68 MB at 1M) exists beside the 68 MB unique index. A single `normalized_email = ANY(…)` query would remove the second round trip and make it droppable, but it depends on whether legacy mixed-case duplicates exist, so it was left. `users` has no `CHECK` for a non-empty or bounded email, and the partial index exempts `normalized_email = ''`, which the application avoids but the database does not enforce (L6).

**Redundant and unused indexes** are in [Contract-phase follow-up](#contract-phase-follow-up). `idx_passkey_challenges_user_purpose` is unused by SQL but `schema_conventions.rs` requires a `user_id`-leading index, so it stays.

**Per-table notes.**

| Table | Notes |
| --- | --- |
| `outbox_messages` | Five indexes: pkey, unique `(id, event_type)`, partial pending (128 kB), `occurred_at` (11 MB, serves only the admin replay), partial `published_at` (11 MB). The mark UPDATE changes `published_at`, indexed twice, so it is never HOT; the claim UPDATE touches only unindexed columns and can be (fillfactor 85). No index on `record_key` (M3). |
| `processed_messages` | pkey plus `expires_at`. `finish()` updates `expires_at`, an indexed column: non-HOT, fine. |
| `mail_deliveries` | Partial `due_idx` (144 kB) serves claims well. `settled_at` partial (17 MB). Claim and renew update only unindexed columns, so they are HOT-eligible when the page has room (hence fillfactor 85). |
| `password_reset_tokens` | Five indexes on a 5M-row table; 1.2 GB of its 1.9 GB is indexes. |
| `auth_refresh_tokens` | `token_hash CHAR(64)` with a unique index; six indexes. The only table whose queries already cast the parameter correctly. |
| `oauth2_family_generations` | Composite primary key only; rows deleted only with their account (section 4). |

## 3. Queries

The inventory covers the 76 statements of `crates/` that run per request, in a worker loop or as a periodic job, with `EXPLAIN (ANALYZE, BUFFERS)` in custom and generic mode. **Appendix A** lists all 76 with the plan, the timings before and after, and what became of each.

Summary of the plans before any fix:

- 21 of the 76 statements exceed 10 ms in custom mode. Seventeen are scans of a large table caused by a type trap (C1, H1), an `OR`/`IN` shape (H2), a missing index (M2, M3), the lease sweep (M1) or an unbounded delete (L5); the other four are the admin-only outbox replay, the two reaper rules that hit the FK trigger or a spent-code backlog, and the deliberate no-cast demonstration.
- The rest are index scans at 0.03 to 0.7 ms. Planning costs 0.1 to 1.8 ms on every call, while the statement cache is off, so planning is the largest part of a point read. With the cache on, the plan is reused (the generic plan after five executions), which is why L2 matters.
- The reaper statements (11 rules plus 3 OAuth tables) take 1.3 to 3.8 ms per 1000 rows, except 17 ms for `recovery_codes` and 72 ms for `oauth2_access_tokens` (the FK trigger of L1).
- Grep results: no `OFFSET`, no `SELECT *`, no query builder, no `lower()`, `LIKE` or `ILIKE` in SQL. `FOR UPDATE` appears in the user, 2FA and password-reset row locks, the outbox relay (without `SKIP LOCKED`, by design: it preserves per-key order), and `FOR UPDATE SKIP LOCKED` in the mail claim and the reaper batches.
- No N+1 reads. N+1 writes are listed under M6.

Rewrites shipped: `$1::bpchar` for every `CHAR(64)` hash comparison (password reset, email change, the confirmation currency join, and the `auth_refresh_tokens` statements that used `::char(64)`), the guarded uuid comparison for `users.id`, and the partial index of M2. The statements of `confirmations.rs` and the revoke-by-user statements were changed by the optimization session and arrived with the merge:

- **Confirmations (fixed: f3e17796).** `crates/identity/user/infrastructure/src/persistence/confirmations.rs` binds the hash as `$1::bpchar`: `BY_HASH` is `… FROM confirmation_tokens WHERE token_hash = $1::bpchar`, the consume `DELETE` is `DELETE FROM confirmation_tokens WHERE token_hash = $1::bpchar AND expires_at > $2 AND EXISTS (SELECT 1 FROM users WHERE users.id = CASE WHEN confirmation_tokens.user_id ~ '<canonical uuid>' THEN confirmation_tokens.user_id::uuid END AND users.email = confirmation_tokens.email)`, and the resend `UPDATE` ends `WHERE user_id = $6 AND token_hash = $7::bpchar`. Before: 52.5 and 25.6 ms (seq scan); the experiment measured 0.30 and 0.28 ms with `::char(64)`; the shipped `::bpchar` form was not re-measured on the full 76-statement run.
- **Revoke-by-user (fixed: 159da608).** `sessions.rs` (`REVOKE_BY_USER`) selects the refresh tokens to revoke with `id IN (SELECT id FROM auth_refresh_tokens WHERE session_id IN (SELECT id FROM revoked) UNION SELECT id FROM auth_refresh_tokens WHERE user_id = $1 AND ($2::varchar IS NULL OR session_id <> $2))`, and `credentials_revoker.rs` revokes the OAuth refresh tokens of a user with `identifier IN (SELECT identifier FROM oauth2_refresh_tokens WHERE user_identifier = $1 UNION SELECT identifier FROM oauth2_refresh_tokens WHERE access_token IN (SELECT identifier FROM oauth2_access_tokens WHERE user_identifier = $1))`. The timings (279 → 5.4 ms, 147 → 1.1 ms) are those of the candidate `UNION` rewrite in Appendix A; the merged statements were not re-measured. Client-wide revocation keeps its `OR` form on purpose.

## 4. Write-heavy tables

### Retention per churn table

Cleanup runs in the `reap` subcommand (a CronJob every 5 minutes, `concurrencyPolicy: Forbid`, 1000 rows per `DELETE`, each batch its own short transaction with `FOR UPDATE SKIP LOCKED`). The table-by-table list, with the job and the variable that sets each window, is in [`docs/operations.md`](../../docs/operations.md#table-maintenance-and-retention). Measured: 300 batches (300k rows) of `password_reset_tokens` with five indexes in 2.0 s, an average 6.6 ms per 1000 rows (the first batch 1.2 s while hint bits were set); about 35 s for the whole 5M-row backlog.

Never cleaned by age:

- **`oauth2_family_generations`**: one row per user and OAuth client pair, written by the revoker's upsert. The reaper does not delete it; the removal of an account (`deleteUser` and the unconfirmed-account reaper) deletes the rows of the user (L4, fixed). 200k rows are 30 MB, so the growth with live accounts is not urgent. Do **not** add a plain age-based rule for live users: `generation()` reads a missing row as 0 (`unwrap_or_default`), so deleting a bumped row would make a refresh token issued before the bump, stamped with the old generation, current again. An age-based rule is safe only for rows older than the longest refresh-token lifetime, and an owner must confirm that bound.
- **`social_identity_unlinks`** goes with the user; bounded.
- **`passkey_challenges::purge_expired`** is an unbounded `DELETE` with no non-test caller; the reaper already covers the table in batches.

A revoked but unexpired session or refresh token stays until its `expires_at` (up to 30 days with remember-me). That costs space only.

### Bloat, HOT and fillfactor

Measured share of HOT updates (updates of non-indexed columns over contiguous ranges, which understates HOT for sparse real traffic):

| Table and update | Fillfactor 100 | Fillfactor 85 or 90 |
| --- | --- | --- |
| `mail_deliveries` claim and renew | 0% | 87% (85) |
| `auth_refresh_tokens` rotate | 0% | 78% (85) |
| `pending_two_factor` attempt counter | 0% | 18% (85; every row updated, dense) |
| `users` TOTP watermark | 0% | 42% (90; dense) |

Without HOT every update writes a new tuple and an entry in every index (six for `auth_refresh_tokens`). Migration `20271221000100` sets `fillfactor` 85 on `mail_deliveries` and `auth_refresh_tokens` only: the two where the gain was large. `pending_two_factor` and `users` got autovacuum settings but no fillfactor: the measured HOT gain on dense updates was 18% and 42%, and the migration does not set it. A fillfactor applies to pages filled afterwards; existing pages are not rewritten, so apply it before the tables fill.

### Per-table autovacuum

Applied by `20271221000100_tune_churn_table_storage` (transactional; `ALTER TABLE … SET` takes `SHARE UPDATE EXCLUSIVE` and rewrites nothing; the down migration resets the same options). The default scale factor of 0.2 waits for a fifth of the table to be dead: 1M tuples on 5M password-reset tokens, 160k on 800k mail rows.

| Table (seeded rows) | Settings | Why |
| --- | --- | --- |
| `mail_deliveries` (800k) | `fillfactor` 85, scale 0.02, threshold 2000, analyze scale 0.02 | 16k dead before a vacuum instead of 160k |
| `auth_refresh_tokens` (1.5M) | `fillfactor` 85, scale 0.02, threshold 5000 | 30k instead of 300k |
| `pending_two_factor` (100k) | scale 0.0, threshold 2000 | short-lived rows, a fixed threshold is better than a percentage |
| `users` (1M) | scale 0.05, analyze scale 0.02 | default would allow 200k dead rows |
| `auth_sessions` (1M) | scale 0.02, threshold 5000 | |
| `password_reset_tokens` (5M) | scale 0.02, threshold 10000, insert scale 0.05 | default 1M dead; measured: 300k deleted rows vacuumed in 1.2 s |
| `outbox_messages` (500k) | scale 0.02, threshold 5000, insert scale 0.02 | keeps the visibility map fresh for index-only counts |
| `processed_messages` (1M) | scale 0.02, threshold 5000 | |
| `oauth2_access_tokens`, `oauth2_refresh_tokens`, `oauth2_authorization_codes` (1M, 1M, 500k) | scale 0.02, threshold 5000 | |

The reaper deletes about 1000 rows per statement, so dead tuples arrive in steady trickles; a 0.02 factor gives cycles of roughly 100k deletions on the largest table. The settings are per-table storage parameters, not session state, so they are pooler-safe. The migration sets no `lock_timeout` because `make pooler-safety` rejects `SET` in migrations; the statements conflict only with DDL and vacuum.

### Partitioning decision: not warranted

- The largest churn table, `password_reset_tokens`, is 5M rows and 1.9 GB. Reaping costs about 6.6 ms per 1000 rows, so about 35 s for the whole backlog, and 300k deleted rows vacuum in 1.2 s.
- The outbox is 500k rows in the bench. Even at 100 events per second with 14-day retention (about 120M rows), batched deletes plus the autovacuum settings above are the first tool.
- **BRIN on `outbox_messages (occurred_at, published_at)` was tested and rejected:** the reaper batch became a seq scan, 1.3 ms → 71 ms (`published_at < cutoff LIMIT` with `FOR UPDATE SKIP LOCKED` cannot use BRIN well).
- Revisit when a churn table exceeds about 100M rows, daily churn exceeds about 20M rows, vacuum cannot keep `n_dead_tup` under about 20% of the table, or the reaper regularly cannot finish inside its 5-minute slot. Then partition `outbox_messages` and `processed_messages` by day on `occurred_at` and `expires_at` and drop partitions instead of deleting. The unique `(id, event_type)` key would have to include the partition key, which is a design change.

### Write cost of indexes

Vacuuming 300k deleted `password_reset_tokens` rows wrote 311 MB of WAL with five indexes against 255 MB with three (−18%), measured in the review session; the output file of that experiment was not kept with the evidence, so treat it as unverified until repeated.

## 5. Server configuration and operations

The server parameters, backup and restore requirements, monitoring queries and alerts, and the saturated-pool runbook are in [`docs/operations.md`](../../docs/operations.md#postgresql) (sections Connection budget, Pooler parameters, Server parameters, Backups, replicas and failover, Monitoring, Runbook: the pool is saturated, Table maintenance and retention). The development database of the compose stack mirrors the parameters (64bd8e6a): `pg_stat_statements` and `auto_explain` preloaded, `track_io_timing`, a 250 ms slow-query log, a 10% `auto_explain` sample, `random_page_cost` 1.1, `idle_in_transaction_session_timeout` 60s. It keeps the default `shared_buffers` of 128MB, so the load-test latencies are not comparable with a tuned CloudNativePG cluster. `pg_stat_statements` is kept out of `template1` so that test databases start empty (a462decc).

One discrepancy between the sources: the connection review recommended `idle_in_transaction_session_timeout` 30s; the documentation and the compose file set 60s. The 60s value stands: the longest idle transaction of the service is the outbox relay publishing a batch, which stops at the first failed publish (`KAFKA_DELIVERY_TIMEOUT_MS`, 5 s).

## 6. Migration safety

- **21 of the 31 migrations run inside a transaction** (sqlx wraps each one); the other ten carry `-- no-transaction` (the concurrent index builds and the batched backfill). the migrator takes an advisory lock and requires a direct connection. Most of them create new tables and indexes on empty tables and take no lock on existing objects.
- **Lock levels of the risky ones:**

| Migration | Statements and locks | Verdict |
| --- | --- | --- |
| `20271201000000_add_owner_to_oauth_refresh_tokens` | `ADD COLUMN` ×2 (`ACCESS EXCLUSIVE`, instant, **held until commit**), then a full-table `UPDATE … FROM oauth2_access_tokens`, then two plain `CREATE INDEX` (`SHARE`). Reproduced on a 1M-row copy: UPDATE 16.6 s plus index builds 2.2 s, about **19 s with every read and write on the table blocked** | Not safe as a pattern. Already applied; do not repeat |
| `20271220000001_link_oauth_refresh_tokens_to_authorization_code` | `ADD COLUMN` (`ACCESS EXCLUSIVE`), a plain `CREATE INDEX` that blocks all access while it builds, `ADD COLUMN replayed BOOLEAN NOT NULL DEFAULT FALSE` (constant default, no rewrite) | Marginal: index build time on a big table |
| `20271220000100_add_created_at_to_users` | `ADD COLUMN created_at TIMESTAMPTZ NOT NULL DEFAULT now()` (`now()` is stable, so metadata-only since PostgreSQL 11), then a plain partial `CREATE INDEX` (`SHARE`, blocks writes for one table scan, about 1 s at 1M rows) | Acceptable at current size |
| `20271221000000_add_mail_deliveries_failed_idx` | `CREATE INDEX CONCURRENTLY`, `SHARE UPDATE EXCLUSIVE`, blocks neither reads nor writes | Safe |
| `20271221000100_tune_churn_table_storage` | `ALTER TABLE … SET (…)`, `SHARE UPDATE EXCLUSIVE`, no rewrite | Safe |
| `20271221005000_add_outbox_claim_columns` | `ADD COLUMN` ×2, nullable (`ACCESS EXCLUSIVE`, catalogue only) | Safe |
| `20271221005100_add_outbox_unsent_key_idx` | `CREATE INDEX CONCURRENTLY`, partial | Safe |
| `20271221010000_mail_deliveries_record_key` | `ADD COLUMN`, nullable | Safe |
| `20271221010100_backfill_mail_deliveries_record_key` | `-- no-transaction` `DO` block that updates in batches of 5,000 rows and commits each | Safe: row locks of one batch at a time |
| `20271221010200_add_mail_deliveries_record_key_idx` | `CREATE INDEX CONCURRENTLY`, partial | Safe |
| `20271221010300_add_mail_deliveries_unkeyed_event_idx` | `CREATE INDEX CONCURRENTLY`, partial | Safe |
| `20271221020000_add_outbox_attempts` | `ADD COLUMN … NOT NULL DEFAULT 0` (constant default, no rewrite) | Safe |
| `20271222000000_add_users_credentials_epoch` | `ADD COLUMN credentials_epoch BIGINT NOT NULL DEFAULT 0` (`ACCESS EXCLUSIVE`, catalogue only, no rewrite); an instance without the column keeps working | Safe |

- **The lesson of `20271201000000`.** Never combine `ALTER TABLE`, a backfill and `CREATE INDEX` in one transaction. For a new column and an index on a large table:
  1. Migration 1 (transactional): `ADD COLUMN`, nullable (instant).
  2. Backfill in batches from the application or a job (keyset, 5k to 10k rows per commit).
  3. Migration 2 (`-- no-transaction`): `CREATE INDEX CONCURRENTLY`, one statement per file.
  4. Migration 3 (transactional): `ADD CONSTRAINT … NOT VALID`, then `VALIDATE CONSTRAINT` (`SHARE UPDATE EXCLUSIVE`) as its own step.
- **`-- no-transaction` convention.** sqlx checks that the file starts with exactly `-- no-transaction`, so the marker is the first bytes of the file. A file with the marker is sent as one simple-protocol query; several statements would become an implicit transaction, in which `CREATE INDEX CONCURRENTLY` refuses to run. So: **one `CONCURRENTLY` statement per file**, and the down file needs the marker too (`DROP INDEX CONCURRENTLY`). A failed concurrent build leaves an `INVALID` index, and `IF NOT EXISTS` then turns a retry into a no-op that records the migration as applied. `migrate` reports the index and fails; repair it with `REINDEX INDEX CONCURRENTLY` (only dropping it leaves it missing once the version is recorded, `docs/operations.md`). `migrate` runs a `-- no-transaction` migration without a lock timeout. A long build runs under `DATABASE_STATEMENT_TIMEOUT`: the Helm Job sets 60s, and `SET statement_timeout` cannot share the file, so raise the variable for that run.
- **Expand-only lint.** `make migration-lint` fails any `DROP`, `RENAME`, `TRUNCATE`, type change, `SET NOT NULL` on an existing column and `NOT NULL` without a default in an `up` migration, because the old version still serves while the new one deploys. That is why this review proposes no `DROP` migration (next section). `make pooler-safety` rejects session state (`SET`) in migrations.
- **`lock_timeout`.** A migration that needs `ACCESS EXCLUSIVE` should fail fast instead of queueing every later statement behind it. `SET lock_timeout` cannot appear in a migration (`make pooler-safety`), so the direct migration connection should carry it as a startup option (`pool.rs`, fixed: 10f36a8f, `DATABASE_LOCK_TIMEOUT`; `migrate` leaves it off for `-- no-transaction` migrations) or as `ALTER ROLE app SET lock_timeout` on the cluster.
- Down migrations were exercised only by the repository's apply, revert and apply catalog test and by the new storage test, not on a populated database.

## Contract-phase follow-up

Five indexes are redundant or unused. **None is dropped in this branch**: `make migration-lint` fails any `DROP` in an up migration ("a migration may only expand the schema"), because during a deployment the previous version still serves, and the rule is not this review's to relax. The drop belongs in a later contract-phase migration after the evidence below is gathered in production.

| Index | Size at seeded volume | Proof it is not needed |
| --- | --- | --- |
| `idx_password_reset_tokens_user_id` | 121 MB at 5M rows | A prefix of `idx_password_reset_tokens_user_used_expires`. Inside a rolled-back `DROP`, the `user_id`-only statements still used the composite (0.04 to 0.22 ms). |
| `idx_password_reset_tokens_created_at` | 31 MB at 5M rows | No statement filters or sorts on `created_at`. |
| `idx_users_initials_id` | 50 MB at 1M rows | No statement in `crates/` references `initials`. |
| `idx_users_confirmed_id` | 52 MB at 1M rows | The unconfirmed-account reaper uses the partial `idx_users_unconfirmed_created_at` (1.1 ms). |
| `idx_auth_sessions_revoked_at` | 6 MB at 1M rows | Statements filter `revoked_at IS NULL` after `user_id` or `id`, served by `idx_auth_sessions_user_revoked` and the pkey. |

Total about 285 MB at seeded volume, and less write amplification (−18% WAL when vacuuming deleted token rows, see above; that figure is unverified). The proof is from the code and from plans on a seeded database, not from production traffic.

**Gate.** Do not drop on this evidence alone. In production:

1. Run `SELECT pg_stat_reset()` once in the application database after a deployment, and note the date. Statistics also reset after a crash recovery, and a replica keeps its own counters, so record every such event.
2. Wait for a full business cycle (at least one month, including any month-end or quarterly job) and read `SELECT relname, indexrelname, idx_scan, pg_size_pretty(pg_relation_size(indexrelid)) FROM pg_stat_user_indexes WHERE indexrelname IN (…)` on the primary **and on every replica that serves reads**. `idx_scan = 0` on all of them is the condition.
3. Then add one contract-phase migration per index, each a `-- no-transaction` file with `DROP INDEX CONCURRENTLY IF EXISTS …` and a matching down file that recreates the index with `CREATE INDEX CONCURRENTLY`, once `make migration-lint` has a sanctioned contract-phase path. That path is a maintainer decision.

Keep `idx_passkey_challenges_user_purpose`, `idx_users_email` (until the sign-in lookup is merged into one query) and `oauth2_clients_active_idx` (about 50 rows, harmless).

## Routed items

These belong to other owners. Rows marked fixed arrived with the merge of the optimization session's branch; the others are still open.

| Area | Recommendation | Evidence |
| --- | --- | --- |
| `pool.rs`: options (fixed in code: 10f36a8f; deployment prerequisite open) | The pool now sends `lock_timeout` and `idle_in_transaction_session_timeout` with `statement_timeout`. The production Pooler must list all three in `track_extra_parameters` before a release that contains 10f36a8f is rolled out; the migrate role (direct connection) is not affected. | Compose pooler tracks them (24cf3a5f); without tracking, every connection fails |
| `pool.rs`: `application_name` (fixed: 10f36a8f) | `user-service-<role>` from the subcommand (`web`, `outbox-relay`, `mail-relay`, `events`, `reap`, `migrate`). | Passes through PgBouncer, verified live |
| `pool.rs`: lifecycle (fixed: 58d35cd2, 10f36a8f; `test_before_acquire` is configurable) | `idle_timeout` 5 min and `max_lifetime` 30 min (below the pooler `server_lifetime` 3600 s) are the defaults; `test_before_acquire` defaults to `true`, and `DATABASE_TEST_BEFORE_ACQUIRE=false` removes the round trip per acquire. | sqlx defaults are 10 min, 30 min and on; see the table in section 1 |
| `pool.rs`: statement cache and the generic-plan trap | The cache can be re-enabled on PgBouncer 1.26.2 with a capacity at or below `max_prepared_statements` (100 locally, 200 in production). **Do not enable it before the partial-index statements carry `AND normalized_email <> ''`** (L2): as a generic plan, `users_by_any_case` goes from 0.54 ms to 72 ms and `users_address_taken` from 0.14 ms to 58 ms (Parallel Seq Scan of 1M users). Planning costs 0.1 to 1.8 ms per call without the cache, so the cache is worth having once L2 is closed. The cache was enabled by owner decision of 2026-12-20 (58d35cd2) while L2 stays open, and turning it off again is no option behind the pooler (H7). | Appendix A, generic column |
| `pool.rs`: `plan_cache_mode` | The pooler tracks it (40601475), so the pool can send `plan_cache_mode=force_custom_plan` as a startup option as a safe default when the cache is on. | `pgbouncer.ini` |
| `confirmations.rs` (fixed: f3e17796) | `BY_HASH`: `token_hash = $1::bpchar` (52 ms → 0.07 ms); the consume `DELETE`: `token_hash = $1::bpchar` and the uuid-guarded join (25.6 ms → 0.06 ms); the `UPDATE … WHERE user_id = $6 AND token_hash = $7` with `$7::bpchar`; tests with a 65-character hash and a non-uuid `user_id`. | `evidence/01`, `evidence/02` |
| Revoke-by-user `OR`/`IN` (fixed: 159da608) | `UNION` rewrite for the session and OAuth user revocations (279 → 5.4 ms, 147 → 1.1 ms, 104 → 0.31 ms). Leave client-wide revocation as is (it mass-updates 20k rows either way; 1.2 s → 3.2 s with `UNION`) and batch it with `LIMIT 5000` and `SKIP LOCKED`. | Appendix A |
| Client-wide revocation (changed) | No longer one statement per table: the client is disabled, then batches of 5,000 rows run, each its own transaction. With 1M access and 1M refresh tokens and a 5 s statement timeout a run took about a minute and a repetition right after it, before any vacuum, under 1 s. It does not use `SKIP LOCKED`. | `credentials_revoker.rs` |
| `deleteUser` outbox scan (fixed: 33768c9f, 6c0aedc3 via `mail_deliveries.record_key`) | `mail_records.rs` seq-scans `outbox_messages` on `record_key` (100 ms at 500k rows, growing linearly with the 14-day retention). **An index on `record_key` was rejected:** 0.31 ms, but outbox INSERT +52% and relay UPDATE +66%. Accept about 100 ms below about 5M outbox rows; beyond that, add a nullable `record_key` to `mail_deliveries` with a partial index, not an index on the outbox. | Experiment, 500k rows |
| Mail lease-expiry sweep | `mail/store.rs` runs `UPDATE … WHERE status = 'pending' AND lease_until <= $1 AND attempts >= $2` before every claim, so on every idle poll: 27 ms cold, 7 ms warm at 4k pending, linear in the backlog. A lease index makes it 0.06 to 0.13 ms but turns claim and renew non-HOT, undoing M5. **Throttle the sweep** (at most every 10 s) instead. | Appendix A, `mail_expire_leases` |

## Outbox relay: leased claim (owner decision of 2026-12-20, relayed by the orchestrator)

### The problem

The relay read its batch with `SELECT … ORDER BY position LIMIT n FOR UPDATE` and kept that transaction open while it called `publisher.publish().await` for each row. A broker stall left a backend `idle in transaction` for as long as the publish timeouts added up. That backend held its row locks and one PgBouncer server connection, and because a transaction that has written (`FOR UPDATE` takes an xid) has a `backend_xid` and a snapshot, it pinned the xmin horizon of the whole database: no vacuum could remove a dead tuple of any table (`auth_sessions`, the token tables, the outbox itself) until the stall ended. Finding H3 recorded this statically, because the bench had no broker. The lock had no `SKIP LOCKED`, so a second relay waited behind the first; that was how the order of one user's events was kept.

### The decision

Owner decision of 2026-12-20, relayed by the orchestrator: replace the held transaction with a **leased claim**. It is commit `804ceaeb` (ADR [0013](../../docs/adr/0013-leased-claim-outbox-relay.md); 17 files: the relay, the store and its port, the configuration rule, two migrations and the tests).

### Claim, publish, mark

- **Claim.** One `UPDATE` (one short implicit transaction) sets `claim_token` (a new UUID per claim) and `claimed_until = now() + OUTBOX_LEASE_MS` on up to `OUTBOX_BATCH_SIZE` rows. The rows come from `WHERE position = ANY(ARRAY(SELECT candidate.position … WHERE published_at IS NULL AND (claimed_until IS NULL OR claimed_until < now()) AND NOT EXISTS (SELECT 1 … earlier … earlier.record_key = candidate.record_key AND earlier.position < candidate.position AND earlier.published_at IS NULL) ORDER BY candidate.position LIMIT $n FOR UPDATE SKIP LOCKED))`. The sub-select runs once, so `SKIP LOCKED` locks exactly the rows that are updated, and concurrent relays take disjoint rows.
- **Publish.** In order of position, through the idempotent producer, with no transaction and no pooled connection. A batch stops when the lease left no longer covers one more publish.
- **Lease.** `OUTBOX_LEASE_MS` defaults to 30000 and must exceed `KAFKA_DELIVERY_TIMEOUT_MS` (default 5000); `0` is rejected, and `serve`, `check-config` and every worker check the rule.
- **Mark.** One `UPDATE` sets `published_at` on the acknowledged rows (`CASE WHEN position = ANY($acknowledged)`) and clears the claim on the rest, with `WHERE position = ANY($claimed) AND claim_token = $token AND claimed_until = $until AND published_at IS NULL`. The token guard means a relay that stalled past its lease, and whose rows another relay claimed, matches nothing: it reports them as not marked (`user_service_outbox_publish_failures_total{reason="lease_lost"}` and a warning) and the other relay publishes them.
- **Per-key order** is a property of the claim, not of a lock: a row is claimable only when no earlier unpublished row of the same `record_key` exists, claimed or not. Rows of one key leave one at a time, in order, whatever the number of relays; a batch holds at most one row per key, so the relay asks again at once after a batch that published something.

### The index and the numbers

Migration `20271221005100` builds `outbox_messages_unsent_key_idx (record_key, position) WHERE published_at IS NULL` with `CREATE INDEX CONCURRENTLY` (a `-- no-transaction` file, one statement). It holds only the unpublished rows, so it stays as small as the backlog, and the guard is one probe per candidate. Migration `20271221005000` adds the two nullable columns; nothing is rewritten. PostgreSQL 19.0, 500,000 rows, 1% unsent (evidence `outbox-lease.txt`):

| Statement | Before the index | After | Note |
| --- | --- | --- | --- |
| Whole claim (100 rows) | 8.8 ms | 4.2 ms | claim columns present, guard probes the new index |
| Row selection of the claim | 3.7 ms | 0.57 ms | |
| Mark (100 rows, 90 acknowledged) | n/a | about 2 ms | driven through the primary key by the claimed positions |
| Worst case: 30,000 unsent rows of one key at the head of the backlog | 587 ms | 223 ms | every later row needs a probe; a single key does not produce such a run in practice |

The old relay query (`SELECT … FOR UPDATE`, 0.19 ms) was cheaper per statement; what it cost was the transaction held across the publish. The claim adds two writes per row, so `outbox_messages` also gets `fillfactor = 85` (b0c121c5): the claim touches only unindexed columns and can be HOT, the mark sets `published_at` (used by the partial indexes) and cannot; measured 2.3% HOT at fillfactor 100 against 11.7% at 85 over 100k rows (`outbox-fillfactor.txt`).

### Evidence under a Kafka stall

Evidence `outbox-kafka-stall.txt`: the compose database, Kafka 4.3.1 single node, `service outbox-relay` with `OUTBOX_BATCH_SIZE=20`, `OUTBOX_LEASE_MS=10000` and `KAFKA_DELIVERY_TIMEOUT_MS=3000`. The broker container was paused for 18 s (15:03:24 to 15:03:42) while 60 rows arrived. In every sample of `pg_stat_activity` the relay backend was `idle` with `backend_xid` and `backend_xmin` NULL, and no backend was idle in transaction. Publish failures were counted (`reason="broker"` 5). After the resume, 90 of 90 rows were published; the topic held 91 records for 90 distinct event ids, so **one duplicate**: delivery is at least once, and per-key order held for every key. The previous pattern, emulated in psql with the same statements, showed one idle-in-transaction backend with a `backend_xid` for the same wait (the old binary was not run).

### Duplicates and consumers

A duplicate appears when a relay publishes and loses its lease before the mark, or the process dies between the acknowledgement and the mark. Within this service every consumer deduplicates on `(event_id, event_type)` through `processed_messages`: `crates/shared/application/src/consumer/worker.rs` claims each message in that log before it runs a handler. The external notification-service reads the `notifications` topic; its side could not be verified here. Its ADR 0017 (at least once, client-side deduplication) says it deduplicates by envelope `id`. That holds only if a row published again carries the **identical envelope id and a byte-identical payload**. It does: the envelope (`id`, `type`, `occurredAt`, `data`) is built once when the row is appended, the notification id is the UUID v5 of `<event id>|<type>`, the relay builds the record from the stored row (key, payload, and the `x-event-id` and `x-event-type` headers from the stored id and type) and generates no uuid or timestamp at publish time. The integration test `a_row_published_again_after_its_lease_ran_out_carries_the_identical_envelope_id_and_bytes` (`crates/shared/infrastructure/tests/integration/outbox.rs`) guards it: the first relay publishes and loses its lease, a second relay claims and publishes the row again, and the two records are equal in key, headers and payload.

### The mail relay

The mail relay holds no lock across the SMTP call: it claims `mail_deliveries` with a lease (`FOR UPDATE SKIP LOCKED` in a short statement) and sends outside any transaction, so it never pinned the horizon. Only the outbox relay did.

## Open items needing an owner decision

1. **Contract-phase drops** (M4): who sanctions a path past the expand-only lint, and when the production `pg_stat_user_indexes` reading starts.
2. **`oauth2_family_generations` retention** (L4): account removal is done. For live users only a bound at the longest refresh-token lifetime is safe, because a missing row reads as generation 0; no age rule exists. Rows kept under a former e-mail address of an account are not removed with it.
3. **`ensure_direct_url`** (M9) and the compose `migrate` service (M10): done.
4. **Multi-row inserts** (M6): `outbox::append`, `MailOutbox::append` and the user batch loop per row.
5. **Production CloudNativePG `Cluster` and `Pooler`**: not in the repository. Someone must apply the parameters of `docs/operations.md` and run the smoke check (`SHOW statement_timeout`, `SHOW lock_timeout` and `SHOW idle_in_transaction_session_timeout` through the pooler, expecting the values that were sent). This includes the H6 prerequisite: `track_extra_parameters` must list the three startup options, or no connection succeeds.
6. **Token hash and user id types** (M7): bytea and uuid for new tables only.
7. **`passkey_challenges::purge_expired`** (L5): remove or batch.
8. **`uuidv7()`** for `mail_deliveries.id` (L3).
9. **Prod verification** of the figures marked *assumed*: `SHOW CONFIG` on the production Pooler, and a `pg_stat_statements` read after a week of traffic to compare against Appendix A.

Resolved since the review: M3 (`deleteUser` and mail cleanup). `mail_deliveries.record_key` and its partial index arrived in 33768c9f, every writer keys its delivery and `deleteUser` removes the user's mail in one transaction since 6c0aedc3. Deliveries written before the column whose outbox row was already reaped stay unkeyed, as the former join missed them too.

## Appendix A: the 76-statement inventory

Custom = what the service did with the statement cache off, which is unsafe behind transaction-mode PgBouncer (H7). Generic = what the statement cache does. "After" is the measured rewrite or index candidate; where a row says fixed, the "after" is the measurement of the candidate rewrite and the hash in the status column is the commit that shipped it (the shipped SQL was not re-measured on this run); where a row says routed or owner decision, the rewrite was measured and the fix is still open. Rows without an "after" had no issue to fix. Plans are the first scan node of the custom plan.

| Statement | Before custom / generic (ms) | Plan before (custom) | After custom / generic (ms) | Status |
| --- | --- | --- | --- | --- |
| `backlog_mail_failed` | 66.15 / 88.02 | Parallel seq scan mail_deliveries | 1.18 / 0.70 | fixed 4e445076 |
| `backlog_mail_pending` | 0.74 / 0.53 | Index-only scan mail_deliveries_due_idx | — | no action |
| `backlog_outbox` | 1.49 / 1.19 | Index scan outbox_messages_pending_idx | — | no action |
| `confirmation_by_hash_CASTED` | 0.57 / 0.18 | Index scan confirmation_tokens_pkey | — | no action |
| `confirmation_by_hash_TEXTPARAM` | 52.49 / 41.78 | Seq scan confirmation_tokens | 0.30 / 0.19 | fixed: f3e17796 (`$1::bpchar`; after-timing is the candidate, not re-measured) |
| `confirmation_by_user` | 0.72 / 0.10 | Index scan uniq_confirmation_tokens_user_id | — | no action |
| `confirmation_consume_delete` | 25.64 / 34.49 | Seq scan confirmation_tokens | 0.28 / 0.12 | fixed: f3e17796 (`$1::bpchar`; after-timing is the candidate, not re-measured) |
| `confirmation_currency_join` | 31.60 / 0.11 | Parallel seq scan confirmation_tokens | 0.22 / 0.08 | fixed b0c7dbc3, e4306809 |
| `emailchg_by_user` | 0.10 / 0.08 | Index scan uniq_email_change_requests_user_id | — | no action |
| `emailchg_currency_join_confirm` | 2006.13 / 1436.34 | Index-only scan users_pkey | 0.34 / 0.25 | fixed b0c7dbc3, e4306809 |
| `emailchg_take_confirm` | 21.68 / 14.69 | Seq scan email_change_requests | 0.22 / 0.08 | fixed b0c7dbc3 |
| `mail_claim` | 0.61 / 0.28 | Index scan mail_deliveries_due_idx | — | no action |
| `mail_expire_leases` | 27.07 / 7.08 | Index scan mail_deliveries_due_idx | 0.13 / 0.06 | routed (sweep throttle) |
| `mail_insert` | 0.45 / 0.17 | insert/write | — | no action |
| `mailrec_delete_for_user` | 99.90 / 79.64 | Seq scan outbox_messages | 0.31 / 0.06 | owner decision (index rejected) |
| `oauth_family_generation_read` | 0.13 / 0.09 | Index scan oauth2_family_generations_pkey | — | no action |
| `oauth_refresh_find` | 0.10 / 0.06 | Index scan oauth2_refresh_tokens_pkey | — | no action |
| `oauth_revoke_client_refresh_OR` | 1157.75 / 1094.81 | Seq scan oauth2_refresh_tokens | 3178.06 / 3439.55 | do not rewrite (3.2 s vs 1.2 s) |
| `oauth_revoke_code_chain_access` | 0.30 / 0.09 | insert/write | — | no action |
| `oauth_revoke_user_access` | 0.72 / 0.35 | Index scan oauth2_access_tokens_user_identifier_idx | — | no action |
| `oauth_revoke_user_client_refresh_OR` | 104.03 / 98.74 | Seq scan oauth2_refresh_tokens | 0.31 / 0.09 | fixed: 159da608 (`UNION`; after-timing is the candidate, not re-measured) |
| `oauth_revoke_user_refresh_OR` | 147.24 / 142.93 | Seq scan oauth2_refresh_tokens | 1.08 / 0.29 | fixed: 159da608 (`UNION`; after-timing is the candidate, not re-measured) |
| `oauth_token_find` | 0.16 / 0.10 | Index scan oauth2_access_tokens_pkey | — | no action |
| `outbox_append` | 0.61 / 0.10 | insert/write | — | no action |
| `outbox_relay_mark_published` | 3.95 / 1.57 | Index scan outbox_messages_pkey | — | no action |
| `outbox_relay_select_for_update` | 0.20 / 0.17 | Index scan outbox_messages_pending_idx | — | no action |
| `outbox_replay_page` | 132.94 / 10.86 | Index scan outbox_messages_pkey | — | admin only; no action |
| `passkey_challenge_claim` | 0.19 / 0.06 | Index scan passkey_challenges_pkey | — | no action |
| `passkey_challenge_purge` | 147.91 / 108.50 | Seq scan passkey_challenges | — | no caller; owner decision |
| `passkey_find_by_credential` | 0.14 / 0.07 | Index scan passkey_credentials_credential_id_key | — | no action |
| `passkey_list_user` | 0.22 / 0.09 | Index scan idx_passkey_credentials_user_id | — | no action |
| `pending2fa_delete_by_user` | 0.29 / 0.15 | Index scan idx_pending_two_factor_user_id | — | no action |
| `pending2fa_find` | 0.18 / 0.10 | Index scan pending_two_factor_pkey | — | no action |
| `processed_claim_upsert` | 0.59 / 0.17 | insert/write | — | no action |
| `pwreset_by_hash` | 579.50 / 557.78 | Parallel seq scan password_reset_tokens | 0.95 / 0.12 | fixed b0c7dbc3 |
| `pwreset_consume` | 450.93 / 434.43 | Index scan idx_password_reset_tokens_expires_at | 0.14 / 0.10 | fixed b0c7dbc3 |
| `pwreset_currency_join` | 2824.59 / 3046.44 | Index-only scan users_pkey | 0.12 / 0.07 | fixed b0c7dbc3, e4306809 |
| `pwreset_delete_for_user` | 0.77 / 0.16 | Index scan idx_password_reset_tokens_user_id | — | no action |
| `pwreset_invalidate_for_user` | 1.81 / 0.04 | Index scan idx_password_reset_tokens_user_used_expires | — | no action |
| `pwreset_lock_user` | 0.21 / 0.11 | Index scan users_pkey | — | no action |
| `reap_auth_refresh_tokens` | 2.01 / 15.32 | Seq scan auth_refresh_tokens | — | no action |
| `reap_auth_sessions` | 1.82 / 19.87 | Seq scan auth_sessions | — | no action |
| `reap_confirmation_tokens` | 3.75 / 1.94 | Index scan idx_confirmation_tokens_expires_at | — | no action |
| `reap_email_change_requests` | 1.71 / 1.18 | Index scan idx_email_change_requests_expires_at | — | no action |
| `reap_mail_deliveries` | 3.36 / 1.48 | Seq scan mail_deliveries | — | no action |
| `reap_oauth2_access_tokens` | 71.69 / 33.23 | Seq scan oauth2_access_tokens | — | no action |
| `reap_oauth2_authorization_codes` | 2.93 / 13.41 | Seq scan oauth2_authorization_codes | — | no action |
| `reap_oauth2_refresh_tokens` | 1.26 / 12.97 | Seq scan oauth2_refresh_tokens | — | no action |
| `reap_outbox_messages` | 3.71 / 1.63 | Seq scan outbox_messages | — | no action |
| `reap_passkey_challenges` | 1.72 / 2.51 | Seq scan passkey_challenges | — | no action |
| `reap_password_reset_tokens` | 3.79 / 18.19 | Seq scan password_reset_tokens | — | no action |
| `reap_pending_two_factor` | 2.19 / 3.70 | Seq scan pending_two_factor | — | no action |
| `reap_processed_messages` | 3.78 / 2.18 | Index scan processed_messages_expires_at_idx | — | no action |
| `reap_recovery_codes` | 17.49 / 10.36 | Index scan idx_recovery_codes_used_at | — | no action |
| `recovery_list` | 0.16 / 0.07 | Index scan idx_recovery_codes_user_used | — | no action |
| `recovery_unused_count` | 0.15 / 0.08 | Index-only scan idx_recovery_codes_user_used | — | no action |
| `refresh_find` | 0.10 / 0.05 | Index scan uniq_auth_refresh_tokens_token_hash | — | no action |
| `refresh_find_NOCAST_demo` | 247.54 / 232.38 | Bitmap heap scan auth_refresh_tokens | — | demonstration only |
| `refresh_mark_rotated` | 0.26 / 0.09 | Index scan uniq_auth_refresh_tokens_token_hash | — | no action |
| `refresh_of_session` | 0.17 / 0.15 | Index scan idx_auth_refresh_tokens_session_revoked | — | no action |
| `refresh_supersede` | 0.37 / 0.29 | Index scan idx_auth_refresh_tokens_session_revoked | — | no action |
| `session_find` | 0.14 / 0.08 | Index scan auth_sessions_pkey | — | no action |
| `session_revoke_by_user` | 278.81 / 275.90 | Index scan idx_auth_sessions_user_revoked | 5.45 / 0.95 | fixed: 159da608 (`UNION`; after-timing is the candidate, not re-measured) |
| `session_revoke_one` | 0.41 / 0.13 | Index scan auth_sessions_pkey | — | no action |
| `session_revoke_with_tokens` | 0.94 / 0.31 | Index scan auth_sessions_pkey | — | no action |
| `signout_email_by_idtext` | 84.19 / 76.65 | Parallel seq scan users | 0.11 / 0.05 | fixed e4306809 |
| `social_find_provider` | 0.13 / 0.09 | Index scan uniq_social_identities_provider_account | — | no action |
| `social_find_user_provider` | 0.19 / 0.15 | Index scan uniq_social_identities_user_provider | — | no action |
| `social_list_user` | 0.17 / 0.15 | insert/write | — | no action |
| `users_address_taken` | 0.14 / 57.83 | Index scan uniq_users_normalized_email | — | dormant (generic plan only) |
| `users_by_any_case` | 0.54 / 71.84 | Index scan uniq_users_normalized_email | — | dormant (generic plan only) |
| `users_by_exact_email` | 0.49 / 0.16 | Index scan idx_users_email | — | no action |
| `users_by_id` | 0.20 / 0.03 | Index scan users_pkey | — | no action |
| `users_confirm` | 0.21 / 0.09 | Index scan users_pkey | — | no action |
| `users_lock_for_update` | 0.15 / 0.13 | Index scan users_pkey | — | no action |
| `users_unconfirmed_reaper` | 1.15 / 0.28 | Index scan idx_users_unconfirmed_created_at | — | no action |

The **After** column of the token-hash rows used `::char(64)` in the experiment; the shipped SQL uses `::bpchar`, which keeps the same plans at 0.03 to 0.3 ms (commit `b0c7dbc3`, evidence 01).

## Appendix B: caveats

- Single runs on a 128MB `shared_buffers` PostgreSQL 19.0 container; cold numbers are higher.
- The HOT experiments update contiguous ranges, which understates HOT for sparse real traffic.
- H3 and the lock-order notes are static analyses. Lock order: email change, password reset and 2FA enrolment lock `users … FOR UPDATE` first, then token tables; account removal runs users, sessions, refresh tokens, then the cleanups; two concurrent revoke-by-user calls for one user could lock the same session rows in different orders, a theoretical deadlock that a retry fixes. The same pattern on `oauth2_access_tokens` was not theoretical: a reuse of a refresh token and an account deletion deadlocked in a stress run, so every revocation of OAuth tokens by user, client or authorization code now locks the access-token rows in identifier order first (`oauth_stress.rs`). All transactions run at `READ COMMITTED`; correctness rests on single conditional statements.
- `outbox_replay_page` is 133 ms custom against 10.9 ms generic on an admin-only path; run `ANALYZE` after bulk backfills. The reaper statements choose a seq scan plus a TID scan when more than about 60% of a table is expired (the backlog state): 1.8 to 3.8 ms per 1000 rows, still fine.
