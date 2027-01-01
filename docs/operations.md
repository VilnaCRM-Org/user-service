# Operations

Runbooks for operating the service and for maintaining the repository that hosts it. Every command named here is a Make target (see `docs/make-targets.md`) or a command of the `service` binary. Variable names and defaults are listed in `docs/environment.md`.

## Contents

- [Migrations and rollback](#migrations-and-rollback)
- [Health-probe runbook](#health-probe-runbook)
- [Dependency loss and timeouts](#dependency-loss-and-timeouts)
- [PostgreSQL](#postgresql)
- [Logs and request ids](#logs-and-request-ids)
- [Shutdown sequence](#shutdown-sequence)
- [Sign-up: consent and the daily mail limits](#sign-up-consent-and-the-daily-mail-limits)
- [Transport security, Kafka ACLs and the gateway network](#transport-security-kafka-acls-and-the-gateway-network)
- [OAuth clients: grants](#oauth-clients-grants)
- [Canary release and post-deploy gate](#canary-release-and-post-deploy-gate)
- [Toolchain update procedure](#toolchain-update-procedure)
- [Tool-version review](#tool-version-review)
- [First measurements](#first-measurements)
- [Build caches in CI](#build-caches-in-ci)
- [Accepted findings: `.trivyignore` and `.gitleaksignore`](#accepted-findings-trivyignore-and-gitleaksignore)

## Migrations and rollback

Migrations are plain SQL files in `migrations/` at the workspace root, written as reversible pairs: `<UTC timestamp>_<snake_case_name>.up.sql` and `.down.sql`. They are embedded in the `service` binary, so the production image needs neither `sqlx-cli` nor the directory. The service never migrates on start: `serve` starts without touching the schema, and migrating is a separate step.

| Task | Command | Result |
| --- | --- | --- |
| Apply every pending migration to the development database | `make migrate` | `applied <n> migration(s)` on stdout; nothing changes when none is pending |
| Revert the most recently applied migration | `make migrate-rollback` | `reverted <version>` on stdout, or `nothing to revert` |
| Create a new reversible pair | `make create-migration name=<snake_case_description>` | an empty `.up.sql` and `.down.sql` |
| Refresh the committed query metadata after a query changed | `make sqlx-prepare` | updated files in `.sqlx/`, committed with the migration |

Both migration commands wait for the database first: one attempt per second until `DATABASE_WAIT_TIMEOUT` elapses (default 30 seconds). Each failed attempt prints `waiting for database (attempt <n>): <error>` on stderr. When the database stays unreachable the command exits with status 1 and prints the connection error. An invalid configuration exits with status 2, and `migrate` exits with status 3 when an index of the schema is invalid (below).

Migrations run over `DATABASE_MIGRATION_URL` when it is set and over `DATABASE_URL` otherwise. Either must be a direct connection: a host named `pooler` or `pgbouncer` (or `DATABASE_POOLED=true`) is refused with status 2, and with `APP_ENV=prod` (the default) a URL without `sslmode=require`, `verify-ca` or `verify-full` is refused as well, because the migrator holds an advisory lock that a pooler in transaction mode cannot keep. `make pooler-safety` fails on SQL that needs session state, and `make migration-lint` on a migration that drops, renames, narrows a type or adds NOT NULL without a default.

Migrations run under `DATABASE_STATEMENT_TIMEOUT` like every statement of the service (default 5 seconds, accepted range 1 millisecond to 24 days; PostgreSQL treats 0 as "no limit", so 0 is rejected). The compose `migrate` service and the Helm Job give the migrate step 60 seconds and a pool of one connection. A statement that runs longer is cancelled with `canceling statement due to statement timeout`, the command exits with status 1 and the compose service `app`, which waits for `migrate`, does not start. Before a long migration such as an index build or a backfill, raise the variable for the migrate step only, for example `DATABASE_STATEMENT_TIMEOUT=30m make migrate`, or set it in the environment of the `migrate` container.

A migration that touches a large table is split so that no step holds a lock for long: an expand step adds the column (a catalogue change), a backfill step copies the data in batches that commit one by one, and each index is built with `CREATE INDEX CONCURRENTLY` in a file of its own. The pattern is the four files `20271221010000` to `20271221010300` (`mail_deliveries.record_key`). A `-- no-transaction` file on its first line runs outside a transaction and holds one statement only, because sqlx sends it as one simple query. A backfill or an index build is still one statement for `DATABASE_STATEMENT_TIMEOUT`, so on a large table raise it for the migrate step; a step that was cancelled is run again with `make migrate` (the backfill keeps the batches it committed, and a concurrent index build that failed leaves an `INVALID` index, which `migrate` reports and `REINDEX INDEX CONCURRENTLY` repairs, see below; do not only drop it, because the retry records the migration as applied and nothing builds a dropped index again). Measured on PostgreSQL 19 with 800,000 `mail_deliveries` (673 MB with its indexes) and as many outbox rows, on the compose image: the single transaction that the earlier one-file version of `20271221010000` ran held `ACCESS EXCLUSIVE` on `mail_deliveries` for about 26 s (the `UPDATE` 24.3 s, the two index builds 1.5 s and 0.5 s) and left 1,291 MB of table and indexes until the next vacuum. The split holds the lock for the `ALTER TABLE` only (about 1 ms); the backfill loop takes 22 s in 160 batches of 5,000, each batch blocking a writer of its rows for tens of milliseconds, and the two concurrent builds take 4.1 s and 0.6 s without blocking reads or writes. Mail deliveries are reaped 30 days after they settle (see Table maintenance and retention), so the table seldom holds more rows than this.

In a deployed environment the production image runs the same step with its first argument: `migrate` applies and `migrate revert` reverts. The compose files run it as the one-shot service `migrate`, which the service `app` waits for.

The migrate Job of the chart sets `DATABASE_LOCK_TIMEOUT` to `migrate.lockTimeout` (2 seconds): every query on a table queues behind a migration that waits to change it, so a migration in a transaction gives up early, is rolled back whole and is retried by the Job. A `-- no-transaction` migration (a concurrent index build, a batched backfill) queues no reader or writer while it waits, and a wait that is cut short leaves an INVALID index, so `migrate` runs it without a lock timeout; `DATABASE_STATEMENT_TIMEOUT` still bounds it. The Job retries `migrate.backoffLimit` times (4) after pauses of 10, 20, 40 and 80 seconds, 150 seconds in all, which leaves the attempts the other half of the 300 seconds that `helm` waits for a hook by default. Attempts that run long (a statement up to `migrate.statementTimeout`, 60 seconds) do not fit: `helm` then gives up at 300 seconds while the Job runs on, so release with `helm upgrade --timeout 11m` (above `migrate.activeDeadlineSeconds`). The next release does not remove a Job that still runs, because its own Job has another name: wait for the old one, or delete it, before you release again. This also holds for `gate-client`: an old one that still runs can write the old client secret over the new one. A second `migrate`, or a retry after a killed one, asks for the advisory lock of the migrator in attempts of 500 milliseconds, for at most `DATABASE_STATEMENT_TIMEOUT`: a session that waited longer would deadlock with a concurrent build and have it cancelled.

A concurrent build that fails (a statement timeout, duplicate rows for a unique index, a lost connection) leaves an INVALID index, which a retry skips because of `IF NOT EXISTS` while it records the migration as applied. So `migrate` ends every run, also one with nothing pending, by looking for invalid indexes in the schema, and exits with status 3 on one until it is repaired; it never changes an index itself. The Job does not retry that status (`podFailurePolicy`). To repair:

1. Read the failure: `kubectl -n <namespace> logs -l app.kubernetes.io/component=migrate --prefix --tail=20` (every pod of every migrate Job that is still there, for an hour at most; `logs job/<name>` picks one pod of one Job, the oldest) shows `error: invalid index <schema>.<name>` and the command for each. After several failed releases, the last line of `kubectl -n <namespace> get jobs -l app.kubernetes.io/component=migrate --sort-by=.metadata.creationTimestamp` is the newest Job ([Names of the hook Jobs](#names-of-the-hook-jobs)).
2. Connect with `psql` as the migration role to the primary, not the pooler (the values of `DATABASE_MIGRATION_URL`), when no long transaction holds the table.
3. Run the command of the message: `REINDEX INDEX CONCURRENTLY <name>;`. For a name that ends in `_ccnew` or `_ccold`, the leftover of a `REINDEX` that failed, the message says `DROP INDEX CONCURRENTLY <name>;`. A unique index that fails on duplicate rows needs those rows corrected first.
4. Run the release again (or `migrate`): it succeeds when no invalid index is left. Argo CD can still refuse the first try with the result of the old failed Job; then sync once more.

An index that another session is still building or rebuilding is invalid too; `migrate` says so and succeeds.

Rules:

1. An applied migration is never edited. A migration that has reached `main` may already have run in other environments; correct it with a new migration.
2. Every migration belongs to one bounded context and touches only that context's tables.
3. Write the `.down.sql` file so that it undoes the `.up.sql` file, and run `make migrate-rollback` followed by `make migrate` once before you commit the pair.
4. Commit `.sqlx/` together with the migration when a query changed, or the offline build fails.
5. A new migration sorts after every migration on `main`. `make create-migration` names it after today, and the embedded versions run ahead of the calendar, so rename both files when the new version is not the highest. A lower version is applied too, but after a rollback the older release takes it for a gap and its `migrate` step fails.

Rollback of a deployment:

1. Deploy the previous image. The schema is expand-only, so the previous release runs on the newer one, and the migrations of the failed release stay applied.
2. Check the readiness endpoint `GET /api/health` (see the next section).

Only a rollback to the immediately previous release is proven: `make schema-compat` runs the tests of the merge base against the new schema, and of nothing older. A much older image passes its `migrate` step too, but when a migration in between has removed something that it reads, its queries fail. Going back one release at a time does not help, because the removal stays applied: check every migration that is newer than the target image for a removal first.

The `migrate` step of the previous image finds applied migrations that it does not know. When they are newer than its own newest migration, it leaves them as they are, writes `the database is ahead of this release, newer migrations stay applied:` with their versions to stderr and succeeds. It still fails for an unknown version below its newest one, for a changed checksum of a migration it knows and for an invalid index. A fix that starts from the previous release therefore keeps the migration files of the failed release: with a newer migration of its own and without them, its `migrate` step fails. An image built before this rule refuses every version it does not know, so a rollback to one fails in the `migrate` step when a newer release has added a migration.

Take a migration back only when the schema itself is the problem: stop the new version and run `migrate revert` with the image of the failed release, once per migration, newest first, before the previous image is deployed. Each call reverts exactly one migration. An image that does not know one of the applied migrations refuses to revert and changes nothing.

A `.down.sql` file that drops a column or table destroys data. Take a backup before a rollback in production and decide whether to restore it.

## Health-probe runbook

`GET /api/health` answers `204` with an empty body when every probe succeeds. Otherwise it answers `500` with a problem document of type `/problems/dependency-unavailable`. Its `failures` member holds one entry per failing dependency, and `detail` joins the messages with a semicolon and a space. The messages are fixed and identical in every environment. The underlying cause is never returned: it is a log line `health probe failed` at `WARN` with the fields `dependency` and `cause` (the whole error chain, outermost first, joined by a colon and a space, for example `probe failed: dispatch failure: <reason>`), and it carries the request id of the probe request.

`GET /ping` and `GET /healthz` are the liveness checks (both answer the same, without a token). They touch no dependency, so a dependency outage never restarts a healthy process. Use `/healthz` or `/ping` for container and process liveness and `/api/health` for readiness behind a load balancer. The management port answers `GET /healthz` too; the chart points the liveness and startup probes there, so that an API listener at `HTTP_MAX_CONNECTIONS` (which accepts no further connection until one closes) does not get the pod restarted. Readiness stays on the API port: a full pod gets no new traffic.

`GET /version.json` answers `{"commit":"<sha>"}`, the commit that the image was built from (`COMMIT_SHA`), or `null` for a build without one. It needs no token, touches no dependency and is never cached: the platform reads it to see which release a host serves.

All probes run concurrently and each has a deadline of `HEALTH_PROBE_TIMEOUT` (default 3 seconds). A probe that hangs counts as failed, and its `cause` is `timed out after 3s`. The adapters have shorter limits of their own (database pool acquisition 2 seconds, the Valkey operations within the probe deadline), so a refused connection reports its real cause and the outer deadline only catches a dependency that hangs.

To see the cause, filter the log for the probe line:

```sh
docker compose logs app | jq -c 'select(.message == "health probe failed")'
```

### `Database is not available`

Wire identifier: `dependency` is `database`. The probe runs `SELECT 1` on the connection pool.

Likely causes:

- the database is stopped, restarting or unreachable from the service (network, firewall, wrong host or port);
- `DATABASE_URL` is wrong, or the credentials were rotated;
- the pool is exhausted: every connection is busy for longer than `DATABASE_ACQUIRE_TIMEOUT` (default 2 seconds), which is a capacity problem rather than an outage;
- the database accepts connections but the statement exceeds `DATABASE_STATEMENT_TIMEOUT`.

Checks:

1. Read the `cause` of the `health probe failed` line with `dependency` equal to `database`.
2. From the same network as the service, connect with `psql` using the host, port and user of `DATABASE_URL`. Never paste the URL into a ticket: it contains the password.
3. Compare `DATABASE_MAX_CONNECTIONS` with the database's connection limit and with the number of running instances.
4. Look for long-running or locked statements in `pg_stat_activity`.
5. After the database is back, the pool reconnects by itself (the pool is lazy); no restart is needed.

### `Cache is not working`

Wire identifier: `dependency` is `cache`. The probe writes the key `health_check` with the value `ok` to Valkey, reads it back and compares. When Valkey does not answer, the probe asks its standby in the database and passes when that answers. So this failure means that neither answers, or that Valkey answers but does not keep what it is given.

Likely causes:

- Valkey is stopped, restarting or unreachable from the service, and the database does not answer either (network, firewall, wrong host or port in `VALKEY_URL`);
- the credentials were rotated or the server refuses them;
- the command takes longer than the Valkey command timeout or the probe deadline.

Checks:

1. Read the `cause` of the `health probe failed` line with `dependency` equal to `cache`. The line `valkey call failed` before it tells why: `stage` (`connect`, `command` or `ping`), `reason` (`timeout` or `error`), `error_kind` (absent when the limit of the service passed first) and `elapsed_ms`. The same line explains `user_service_rate_limit_store_failures_total`, which counts neither the call of the health check itself nor the read cache, and without the log `user_service_valkey_call_failures_total` counts the same failures by `stage` and `reason`.
2. From the service's network connect with `valkey-cli` using the host and port of `VALKEY_URL` and run `SET` and `GET` on a key that begins with `us:`, the only prefix that the login of the service may use. Never paste the URL into a ticket: it can contain the password.
3. Check that `HEALTH_PROBE_TIMEOUT` is longer than the Valkey connection timeout and two command timeouts, so that time is left to ask the standby; configuration validation enforces this.
4. After Valkey is back, the connection is opened again by itself; no restart is needed.

An outage of Valkey alone does not show here: see [Valkey lost](#valkey-lost).

### Kafka is not part of readiness

`/api/health` does not ask Kafka: a request only writes its events to the outbox, so an outage of the brokers delays events and takes no web pod out of rotation (ADR 0006). Watch `user_service_outbox_publish_failures_total`, `user_service_outbox_pending` and `user_service_outbox_oldest_age_seconds`, and follow [UserServiceOutboxPublishFailures](runbooks/UserServiceOutboxPublishFailures.md).

Wrong Kafka settings are caught by the outbox relay. It beats its heartbeat only after the brokers have answered a metadata request once, so a relay that cannot reach them (`KAFKA_BOOTSTRAP_SERVERS`, the security protocol, the SASL user and password, the certificate authority or the network) fails its startup probe and the rollout of `worker-outbox` stops at the new pod. Its log holds `kafka call failed` entries with the `operation` `metadata` and a `reason` (`tls`, `credentials`, `timeout` or `broker`). A missing topic or ACL is not found this way: it shows as a publish failure.

### `Key material is not readable`

Wire identifier: `dependency` is `key_material`. The probe reads the four mounted key files (`JWT_PRIVATE_KEY_FILE`, `JWT_PUBLIC_KEY_FILE`, `OAUTH_PRIVATE_KEY_FILE`, `OAUTH_PUBLIC_KEY_FILE`) and fails when one is missing, unreadable or empty.

Likely causes:

- the secret is not mounted at the configured path, or the mount is not readable by the user of the process;
- a rotation replaced a file with an empty one.

Checks:

1. Read the `cause` of the `health probe failed` line with `dependency` equal to `key_material`; it names the file.
2. Check the mount and the file permissions from inside the container.

While a key is unusable the service still starts, signs and verifies nothing, and leaves the load balancer through readiness. Liveness stays healthy, so the process is not restarted.

### Several failures at once

When more than one probe fails, `detail` lists all messages in registration order (database, cache, key material) and `failures` holds one entry for each. Work through each section above independently. A body that contains the message of a healthy dependency is a defect; report it.

### Starting without dependencies

`serve` does not wait for dependencies. With the database, Valkey and the key files unavailable (and Kafka, which readiness does not ask), `/ping` and `/healthz` answer at once and `/api/health` answers with the problem document within about 4 seconds, naming each. This is the intended behaviour, not a failure of the service.

## Dependency loss and timeouts

Every call to a dependency has a timeout, and a lost dependency has a defined behaviour. The defaults below are asserted by `crates/service/tests/integration/timeouts.rs` (the `every_timeout_has_its_documented_default` test), and each behaviour by the integration test named in the last column; none of these tests stops a shared container, they use a closed port, a listener that never answers or a fault-injecting fake.

### Timeout inventory

| Dependency | Variable | Default | When it expires | Test |
| --- | --- | --- | --- | --- |
| A whole HTTP request | `HTTP_REQUEST_TIMEOUT` | 10 seconds | The request is cut off with 503 and the problem `The request exceeded its time budget.` | `timeouts.rs` |
| Health probe | `HEALTH_PROBE_TIMEOUT` | 3 seconds | The probe counts as failed with `timed out after 3s`. | `timeouts.rs` |
| PostgreSQL pool | `DATABASE_ACQUIRE_TIMEOUT` | 2 seconds | The caller gets an error; the request answers with the problem of the database. | `timeouts.rs` |
| PostgreSQL statement | `DATABASE_STATEMENT_TIMEOUT` | 5 seconds | The server cancels the statement. | `timeouts.rs` |
| Valkey connection | `VALKEY_CONNECT_TIMEOUT` | 500 milliseconds (production: 1500) | The store is unavailable; see the behaviour below. | `timeouts.rs`, `valkey_loss.rs` |
| Valkey command | `VALKEY_COMMAND_TIMEOUT` | 250 milliseconds (production: 400) | The store is unavailable; see the behaviour below. | `timeouts.rs`, `valkey_loss.rs` |
| Kafka delivery | `KAFKA_DELIVERY_TIMEOUT_MS` | 5000 milliseconds | The record is not acknowledged; its outbox row stays pending. | `timeouts.rs`, `broker_outage.rs` |
| SMTP exchange | `SMTP_TIMEOUT` | 5 seconds | One delivery attempt, the connection and the greeting included; the delivery fails transiently and the mail relay tries again. | `timeouts.rs` |
| Object store (avatars) | the request timeout, `HTTP_REQUEST_TIMEOUT` | 10 seconds | The call fails after at most two repeats inside that budget. | `timeouts.rs` |
| Social provider, connection | `OAUTH_PROVIDER_HTTP_CONNECT_TIMEOUT_MS` | 1500 milliseconds | The call fails; it is repeated `OAUTH_PROVIDER_HTTP_MAX_RETRIES` times (default 1). | `timeouts.rs` |
| Social provider, whole call | `OAUTH_PROVIDER_HTTP_TIMEOUT_MS` | 5000 milliseconds | The call fails; the sign-in answers with the provider problem. | `timeouts.rs` |
| Feature-flag relay | `FEATURE_FLAGS_TIMEOUT` | 200 milliseconds | The flag takes its default. | `timeouts.rs` |
| HTTP request head | `HTTP_HEADER_READ_TIMEOUT` | 10 seconds | The connection is closed without an answer; a client that trickles header lines cannot hold it open. | `serve.rs` unit tests |
| Shutdown | `SHUTDOWN_GRACE_PERIOD` | 10 seconds | Requests still running are cut off and the process exits with status 1. | `timeouts.rs` |

The feature-flag relay is reached over plain `http://` in production (`FEATURE_FLAGS_OFREP_URL=http://flags.flags.svc:1031` in `values-prod.yaml`). That is a deliberate choice, not an omission: the relay is a service of the `flags` namespace of the same cluster, only the web pods carry the label that opens the way to it (`vilna.io/egress-flags`; the network policies of the platform read it, [platform.md](platform.md)), and the request holds no credential. If the relay is moved outside the cluster, switch the URL to `https://` and ask the platform for a way to the new address.

#### Name lookups and the Valkey connection budget

`VALKEY_CONNECT_TIMEOUT` is one budget for the whole of opening a connection. With a Sentinel URL that names one node the service opens three connections in turn: to the Sentinel, where it asks for the primary; to the primary, to check its role; and to the primary again, for the commands. That is three TLS handshakes, and up to three name lookups (none for a primary that Sentinel names by its address). With several nodes it asks the next one only when a node does not answer, so each silent node adds a connection and up to 1.5 seconds. The client library applies the budget to the last connection only: the first two have its own limits of 1 second to connect and 500 milliseconds for an answer. The service therefore tries once more when an attempt ran into one of these limits, inside the same budget, and logs `valkey is asked a second time`, so it adds nothing to the sums for `/api/health` below. Production sets `1500ms` (`values-prod.yaml`), which leaves about 500 milliseconds for the second attempt after a first one that used its 1 second; the default stays 500 milliseconds, too short for that second attempt. The web pods, the only ones that reach Valkey, set `RES_OPTIONS` to `ndots:3 timeout:1 attempts:3` (the chart sets the variable and not `dnsConfig`, which the offline admission checker of the platform refuses). The image is Debian (glibc), which reads it over `/etc/resolv.conf`: a lost DNS packet is sent again after 1 second instead of 5; the full names of the cluster (`*.svc.cluster.local`) are asked as they are; a name with fewer than 3 dots, such as `pg-pooler.databases.svc`, still goes through the search domains first. These options hold for every name that the web pods resolve.

The price of the longer budget shows when Valkey accepts no connection and does not refuse it either: the callers of one process connect one after another, so each waits up to 1.5 seconds per caller ahead of it, up to `HTTP_REQUEST_TIMEOUT`.

`GET /api/health` can wait for Valkey twice. It first passes the rate limiter (`limit_rate`), which takes a token from the global bucket in Valkey outside `HEALTH_PROBE_TIMEOUT` and lets the health check through when the store cannot answer; the probes run after it. "Limiter" in the table is what the rate limiter waits before the probes start. The kubelet waits 5 seconds for the readiness answer.

`VALKEY_COMMAND_TIMEOUT` is the limit of one command and of the `PING` of an idle connection. The default is 250 milliseconds; production sets `400ms` (`values-prod.yaml`), because its servers freeze for short moments, and one TCP retransmission alone takes at least about 200 milliseconds.

| Case | Sum with 250 ms | Sum with 400 ms (production) | Sum with 500 ms | Limit |
| --- | --- | --- | --- | --- |
| Cache probe on a new connection: connect, `SET`, `GET` | 1.5 + 0.25 + 0.25 = 2 s | 1.5 + 0.4 + 0.4 = 2.3 s | 1.5 + 0.5 + 0.5 = 2.5 s | `HEALTH_PROBE_TIMEOUT`, 3 s |
| Valkey hangs: limiter (`PING`, connect), then the connect of the cache probe | 0.25 + 1.5 + 1.5 = 3.25 s | 0.4 + 1.5 + 1.5 = 3.4 s | 0.5 + 1.5 + 1.5 = 3.5 s | kubelet, 5 s |
| Limiter (`PING`, late connect, script that times out), then a cache probe that succeeds as late as it can | 2 + 2 = 4 s | 2.3 + 2.3 = 4.6 s | 2.5 + 2.5 = 5 s | kubelet, 5 s |
| Limiter (`PING`, connect that fails), then a probe that uses its whole deadline | 1.75 + 3 = 4.75 s | 1.9 + 3 = 4.9 s | 2 + 3 = 5 s | kubelet, 5 s |
| Limiter (`PING`, late connect, script that times out), then the same | 2 + 3 = 5 s | 2.3 + 3 = 5.3 s | 2.5 + 3 = 5.5 s | kubelet, 5 s |

400 milliseconds is chosen because 500 leaves nothing below the 5 seconds in the third and the fourth case. Only the last case passes the limit of the kubelet. A probe that used its whole deadline has failed, so the pod is not ready either way; what is lost is the answer that names the dependency. The exception is a database probe that succeeds after more than 2.7 seconds in the same moment: the kubelet then counts one failed check, of the three in a row that take a pod out of rotation. A caller that also waits for other callers to connect first can exceed the 5 seconds with any of the values.

What the longer limit costs: while Valkey does not answer, a request waits up to 0.15 seconds longer for each command, and up to 0.3 seconds longer (2.3 instead of 2 seconds) for the database after a failed `PING`, a late connect and a command that times out. The callers that wait for the connection wait once more for the `PING`, 0.15 seconds longer, and not once per caller: the first of them drops the dead connection. All cases stay below `HTTP_REQUEST_TIMEOUT` (10 seconds).

The sums are those of the first requests of an outage. Each call to Valkey is given up after `VALKEY_CONNECT_TIMEOUT` and two commands (2.3 seconds in production), also when other callers connect before it, and then the database answers; a request that makes several calls, as a sign-in does, can wait for each of them. After five such failures the breaker is open and only one request in 5 seconds waits for Valkey ([Valkey lost](#valkey-lost)).

What it does not cover: a command that is under way when Valkey stops for longer than 400 milliseconds fails, and it is not sent again. A connection that was idle for more than 1 second has more room, because a failed `PING` is followed by a new connection within `VALKEY_CONNECT_TIMEOUT`, and the caller fails only when that fails too. `user_service_valkey_call_failures_total` tells the two apart ([metrics.md](metrics.md)).

The configuration rejects a start in which the request timeout is not above the probe timeout, or the probe timeout below the database or Valkey timeouts, so that an outer limit never hides the real cause of an inner one.

### The database pool and the pooler

The pool opens connections on demand (`DATABASE_MIN_CONNECTIONS`, default 0, keeps that many open while idle) and pings an idle connection before it hands it out (`DATABASE_TEST_BEFORE_ACQUIRE`, default `true`). The ping costs one round trip on every acquisition after an idle period and finds a connection that PgBouncer or the server closed; with `false` such a connection fails its first statement instead, so switch it off only after a measurement.

The waits nest from the inside out: a caller waits at most `DATABASE_ACQUIRE_TIMEOUT` (2 seconds) for a connection of the pool, PgBouncer lets a client wait at most `query_wait_timeout` for a server connection, and the whole request is cut off after `HTTP_REQUEST_TIMEOUT` (10 seconds). `query_wait_timeout` is 5 seconds in the compose pooler, but PgBouncer's own default is 120 seconds, so the production `Pooler` must set it explicitly below `HTTP_REQUEST_TIMEOUT` (see [Pooler parameters](#pooler-parameters)). Keep `DATABASE_ACQUIRE_TIMEOUT` below `query_wait_timeout`, which stays below `HTTP_REQUEST_TIMEOUT`, so that the pool gives up first and the request is never cut off while it still waits for a connection or a queued query; check the three values together at rollout.

The pool keeps a statement cache on every connection (`DATABASE_STATEMENT_CACHE_CAPACITY`, default 100, the default of sqlx). Behind PgBouncer in transaction mode two transactions of one client run on different server connections, so a named prepared statement works only because PgBouncer 1.21 and later tracks the protocol-level statements of each client and prepares them again where the next transaction runs. The deployment therefore has a requirement: the PgBouncer of the platform (the CloudNativePG `Pooler`) must run version 1.21 or later and set `pgbouncer.parameters.max_prepared_statements` to at least `DATABASE_STATEMENT_CACHE_CAPACITY`; the compose pooler sets 100 in `scripts/compose/pgbouncer/pgbouncer.ini`, and this repository does not render the production `Pooler`. **`DATABASE_STATEMENT_CACHE_CAPACITY=0` is not a fallback behind the pooler.** It makes sqlx send every statement as the unnamed prepared statement, which PgBouncer in transaction mode does not track: under a burst of clients the server answers `08P01` ("bind message supplies N parameters, but prepared statement requires M") or `26000` ("unnamed prepared statement does not exist"). The service therefore refuses `0` when `DATABASE_URL` goes through the pooler (a host label that contains `pooler` or `pgbouncer`, or port 6432), at startup and in `service check-config`; `0` is accepted only for a direct database URL. Where the pooler cannot meet the requirement above (PgBouncer 1.21 or later, `max_prepared_statements` at least `DATABASE_STATEMENT_CACHE_CAPACITY`), fix the pooler; do not turn the cache off. `make integration-tests-pooler` runs the integration suite through the compose pooler, the statement-cache tests and the burst test (32 clients, 20 iterations each, statements of 1 to 4 parameters, zero errors expected) included.

The service decides whether `DATABASE_URL` goes through the pooler from `DATABASE_POOLED` when it is set (`true` or `false`) and otherwise guesses from the URL: a host label that contains `pooler` or `pgbouncer`, or the port 6432. A guess fails for a pooler under another name, so declare it. The Helm chart sets `DATABASE_POOLED=true` on the web, worker and reaper pods (`database.pooled`) and `false` on the migrate Job; the compose files set `false`, because their `DATABASE_URL` names the database. In `prod` a statement cache of `0` is refused unless `DATABASE_POOLED=false` is declared. `service check-config` prints `DATABASE_POOLED: <value> (declared)` or `(guessed from DATABASE_URL)`.

The pool sends three timeouts as startup options of every connection: `statement_timeout` (`DATABASE_STATEMENT_TIMEOUT`, 5 seconds), `lock_timeout` (`DATABASE_LOCK_TIMEOUT`, 5 seconds: a statement that waits for a lock this long is cancelled, so a stuck lock never queues the requests behind it for a whole statement timeout each) and `idle_in_transaction_session_timeout` (`DATABASE_IDLE_IN_TRANSACTION_TIMEOUT`, 30 seconds: a session that holds a transaction open and sends nothing is ended, which frees its locks and its server connection; the longest transaction of the service, a relay batch, publishes in a fraction of it). PgBouncer refuses a startup parameter that it does not track, so the production CloudNativePG `Pooler` needs `pgbouncer.parameters.track_extra_parameters` to list `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`, as the compose pooler does in `scripts/compose/pgbouncer/pgbouncer.ini`. This repository does not render the production `Pooler`. `DATABASE_IDLE_TIMEOUT` (5 minutes) closes a connection that nobody used and `DATABASE_MAX_LIFETIME` (30 minutes) replaces every connection once, so that a server connection that the pooler or a failover left behind does not stay in the pool.

Every connection is named `user-service-<role>` in `pg_stat_activity` (`application_name`): `web`, `web-fallback`, `outbox-relay`, `mail-relay`, `consume`, `reaper`, `replay-outbox`, `register-oauth-client`, `seed-oauth-client` or `migrate`.

### Valkey lost

The database stands in for Valkey ([ADR 0014](adr/0014-database-standby-for-valkey.md)), so a loss of Valkey alone costs latency and refuses no request, with one exception: a social sign-in that began before it fails, and the user has to start it again. The rate limiters, both lockouts, the resend limits and the states of the social sign-in go to two small unlogged tables, `fallback_buckets` and `fallback_entries`. The read cache does not: a read goes to its source, as for a cache miss.

**The breaker.** Each web process has one for each Valkey server. Five failed calls in a row open it. While it is open no request waits for Valkey; every 5 seconds one request probes it, and an answer closes the breaker. A failed call below the threshold is also answered by the database. A call that Valkey counted but did not answer in time is counted again in the database, so a client can lose an attempt to it and never gains one. A caller that goes away after the time of a command counts as a failed call. When `VALKEY_LOCKOUT_URL` names another server, that server has a breaker of its own, and `user_service_valkey_breaker_open` is 1 while either is open.

| What | While Valkey is away | When it is back |
| --- | --- | --- |
| Rate limits | counted in the database with the same limits | the buckets of Valkey count again |
| A lock of a sign-in or a second factor | set in the database; a lock that Valkey set holds, because the failure that sets or meets it copies it to the database | a lock of either store holds until it expires, because each check reads both |
| Failures towards a lock | counted in the database, from zero | the count of Valkey goes on |
| A password reset | clears the database, and notes what Valkey still has to forget | the note is made good before the key is next believed; until Valkey has confirmed it, failures are counted in the database |
| Social sign-in | a flow that began before the outage fails and has to be started again | a flow of either store completes once |

**What a guesser gains.** Each store keeps its own count and its own bucket, so an outage gives one more budget for the window that is running, at most twice the normal one, however often the breaker opens and closes in it, plus the first guess that Valkey answers with its lock, which no store counts, and those in flight at that moment. Valkey counts nothing while its lock stands, so every failure that it answers with a lock copies the lock to the database for the time that is left, and fails when the copy does. Only a lock that Valkey set without its answer arriving, or before the release with the standby, has no copy: it does not hold while Valkey is away, and the first failure that Valkey answers copies it.

**When the database does not answer either**, everything fails closed as before: a request that a limiter counts and a sign-in get 503 with `Retry-After`, the check of a second-factor code a 500 before the code is looked at, and `GET /api/health` fails. The lockouts and the social states ask the database also while Valkey answers, so a database that is down fails them too; a sign-in reads its account there anyway.

**Readiness** stays 204 while the standby answers. The probe uses the pool of the standby, so a flood that keeps its 4 connections busy for a second during an outage of Valkey fails the probe. When the database fails, the log has one error line in 10 seconds with the reason; `user_service_store_fallback_total{outcome="failed"}` counts every one of a request, but not a failure that only the readiness probe met: that one is in the log alone (`health probe failed`). The outage shows in the metrics (`user_service_valkey_breaker_open`, `user_service_store_fallback_total`), in one warning when the breaker opens and one line when it closes, and in the alerts [UserServiceValkeyBreakerOpen](runbooks/UserServiceValkeyBreakerOpen.md) and the ones after it. A new version that cannot reach Valkey is still stopped in its canary. The server of a separate `VALKEY_LOCKOUT_URL` is called only by a sign-in or a second-factor check, so a canary that serves none of them passes while that server is away.

**Limits of the standby.** It has a pool of its own of 4 connections per web pod, so it takes none from the other queries. It waits at most 1 second for a connection, 500 milliseconds for a statement and 250 milliseconds for a row; these are constants. A crash or a failover of PostgreSQL empties the unlogged tables, as a restart empties Valkey: the counters start from zero, and a password reset that was still due in Valkey is forgotten, so a lock that Valkey kept can hold until it expires. All requests of one bucket update one row, one after the other; see the ADR for the measurements. `service reap` deletes what has expired.

**Asking Valkey by hand.** `valkey-cli` does not read a Sentinel URL (`rediss+sentinel://`, prod): ask a Sentinel for the primary, then the primary. Both take the ACL user of `VALKEY_URL` and the authority of the ConfigMap `valkey-ca`; run it where the network policies let you reach Valkey.

```sh
valkey-cli -h valkey-sentinel.valkey.svc.cluster.local -p 26379 --tls --cacert ca.crt --user "$VALKEY_USER" --askpass sentinel get-master-addr-by-name valkey
valkey-cli -h "$PRIMARY_HOST" -p "$PRIMARY_PORT" --tls --cacert ca.crt --user "$VALKEY_USER" --askpass ping   # the two lines of the answer above
```

### Kafka lost

Registrations never wait for Kafka: the event is written to the outbox in the same transaction as the account. While the broker is down `outbox-relay` publishes nothing, counts `user_service_outbox_publish_failures_total` and asks again once per `OUTBOX_POLL_INTERVAL_MS`; the rows stay pending in order. After recovery every pending row is published. The backlog gauges show the wait.

**The relay holds no transaction while it publishes.** It claims a batch under a lease with one short statement (`claim_token`, `claimed_until = now() + OUTBOX_LEASE_MS`), publishes with no transaction and no pooled connection held, and marks the rows with a second short statement that matches only rows that still carry its token. A stalled broker therefore leaves no `idle in transaction` backend and no `backend_xmin` behind, and vacuum is not held back. Several relays run side by side: each row is claimed by one of them for the length of the lease, and a row whose lease ran out (a relay that crashed or stalled past `OUTBOX_LEASE_MS`) is claimed again by any relay. A row is never claimed while an earlier row of the same `record_key` is unpublished, so the events of a user leave in order, one row of a key per round. Delivery is at least once: a relay that published and then lost its lease cannot mark the row, which another relay publishes again (`user_service_outbox_publish_failures_total{reason="lease_lost"}` counts it, and the consumers deduplicate on the event id). `OUTBOX_LEASE_MS` must exceed `KAFKA_DELIVERY_TIMEOUT_MS`, and the relay stops a batch when the lease left no longer covers one more publish. To see claims: `SELECT position, record_key, claimed_until FROM outbox_messages WHERE claim_token IS NOT NULL AND published_at IS NULL`. To give a stuck claim back at once: `UPDATE outbox_messages SET claim_token = NULL, claimed_until = NULL WHERE published_at IS NULL AND claim_token IS NOT NULL`.

Measured on PostgreSQL 19 with 500,000 outbox rows (1 % unpublished, 200,000 keys): selecting the 100 rows to claim takes 0.6 ms through `outbox_messages_unsent_key_idx` and `outbox_messages_pending_idx` (3.7 ms without the per-key index, because the guard then hashes the whole unpublished set), the claim as a whole 4.2 ms and the mark 2 ms. The per-key guard is one index probe per candidate row, so a run of unpublished rows of a single key at the head of the backlog is skipped one probe each (30,000 rows of one key: 0.22 s per claim).

### SMTP or the object store lost

A mail that the relay cannot hand over stays in `mail_deliveries` and is retried; the request that queued it is already answered. An avatar upload or read fails with the problem of the storage after the budget above and changes nothing else.

The claim of a mail delivery sweeps the rows whose last lease ran out with no attempt left (`failed`, `lease_expired`) at most once every 10 seconds (`LEASE_SWEEP_INTERVAL` in `crates/shared/infrastructure/src/mail/store.rs`; a constant, not a setting), so a claim is one statement. Such a row is failed at most 10 seconds after its lease ends, and it is never handed out for another attempt in between. While a claim runs, the relay keeps recording the deliveries it already holds.

## PostgreSQL

The service talks to PostgreSQL 19 through a PgBouncer pooler in transaction mode (a CloudNativePG `Pooler`), except the migration, which uses the primary directly. The repository ships no `Cluster` or `Pooler` manifest: the platform owns them. This section lists what that manifest must contain, so that the settings below are requirements and not suggestions. The compose stack mirrors them for development and CI (`docker-compose.yml`, `scripts/compose/pgbouncer/pgbouncer.ini`).

### Connection budget

Every role opens its own sqlx pool of at most `DATABASE_MAX_CONNECTIONS` client connections to the pooler, and a process opens exactly one pool. The web process has a second, small one for the [standby of Valkey](#valkey-lost): at most 4 connections, opened on demand. The checks of the lockouts and the social sign-in use it also while Valkey answers. An outage of Valkey therefore takes no connection of the main pool; the server connections of the pooler are shared by both. The web process builds its main pool once at startup (`Adapters::connect`) and every repository, store and probe of the process is built over a clone of that pool; no handler can construct a pool, because the pool is a required argument of its wiring. A test fails when a source file other than the one pool builder of a role calls `connect_lazy`, and another drives the routes of the features with the pool exhausted to prove that none of them finds a connection elsewhere. A pod therefore holds at most `DATABASE_MAX_CONNECTIONS` client connections (a web pod 4 more), not a multiple of it. The chart sets the value per role (`database.maxConnections` in `values.yaml`; `config.DATABASE_MAX_CONNECTIONS` is refused), and a role that needs a connection for the length of one statement does not need ten. The outbox relay and the reaper are serial and need two or three. The mail relay is not: it settles `MAIL_RELAY_CONCURRENCY` deliveries (default 8) at once, each taking a pooled connection for every statement it runs (the currency check, the lease renewal and the outcome; none is held across the SMTP exchange), and its claim loop takes a connection only between the deliveries. Its pool is therefore the concurrency plus one of margin plus one of headroom, 10. With a smaller pool the deliveries queue for a connection, the ones that wait longer than `DATABASE_ACQUIRE_TIMEOUT` (2 s) fail as a store failure, and their mails wait for the next round and for the 30 s retry delay: the load-test stack ran into this with a pool of 3 and received 77 of 110 confirmation mails in a minute. The relay protects itself: it runs at most `DATABASE_MAX_CONNECTIONS` minus one deliveries at once (one connection is a safety margin; the claim runs serially in the loop and needs none of its own) and logs a warning (`MAIL_RELAY_CONCURRENCY is above what DATABASE_MAX_CONNECTIONS serves`) when that is fewer than the configured number, and `service mail-relay` exits with status 2 when `MAIL_RELAY_CONCURRENCY` is set above that limit.

```text
client connections = (web + 4) x (HPA maxReplicas + maxSurge) + (outboxRelay + mailRelay) x outbox replicas
                   + events x events replicas + reap + migrate
server connections = pooler instances x (default_pool_size + reserve_pool_size)      per database and user
requirement        : client connections       <  max_client_conn x pooler instances
                     server connections       <= max_connections - superuser_reserved_connections - CNPG and monitoring (about 10)
```

| Role | Per pod | Pods (prod) | Connections |
| --- | --- | --- | --- |
| web | 8, and 4 for the standby of Valkey | up to 6 (HPA), 7 during a rollout (`maxSurge` 1) | 72 steady, 84 at the peak |
| outbox relay | 3 | 1 (2 on surge) | 3, 6 |
| mail relay | 10 | 1 (2 on surge) | 10, 20 |
| events consumer | 4 | 2 (3 on surge) | 8, 12 |
| reaper | 2 | 1 (a CronJob that forbids overlap) | 2 |
| migrate | 1 | 1, before the rollout, **direct to the primary** | 1 (not through the pooler) |

Through the pooler: 72 + 3 + 10 + 8 + 2 = 95 in steady state at the HPA maximum, and 84 + 6 + 20 + 12 + 2 = 124 while a rollout surges every workload. Required Pooler parameters give room for both:

- `max_client_conn` 400 per pooler instance (three instances: 1200 slots, 124 used). The default of CloudNativePG is 100 per instance and a default pool of ten per role (`DATABASE_MAX_CONNECTIONS` default 10) would reach about 150 clients.
- `default_pool_size` 20 and `reserve_pool_size` 5 (with `reserve_pool_timeout` 3): the service uses one database user, so one pool per instance, 25 server connections at most, 3 x 25 = 75 for three instances.
- Postgres: 75 + 3 (`superuser_reserved_connections`) + about 10 (CNPG, exporter, replication) = 88, below the default `max_connections` of 100. Set `max_connections` to 150 so that a restarted pooler instance, which briefly keeps its old server connections, does not hit the limit. Add `max_db_connections` 60 per instance when PgBouncer, not Postgres, should be the one that refuses.
- A pool smaller than the number of concurrent requests is not an outage: a request waits for a connection for `DATABASE_ACQUIRE_TIMEOUT` (2 s). Raise a pool only after reading `user_service_db_pool_*` (see `docs/metrics.md`) and `SHOW POOLS`.

Compose and CI: the pooler of the compose stack has `max_client_conn` 200, `default_pool_size` 4 and no reserve, and PostgreSQL has the default `max_connections` of 100 (97 usable). Every database and user pair is a pool of its own, and the pooler tests create a database per test, so the limit that matters is the number of pairs that are open at the same time: 97 / 4 = 24. `server_idle_timeout = 2` closes the server connections of a finished test within two seconds, which keeps the count below that; `max_client_conn` 200 is above the client connections of the largest test run. `query_wait_timeout = 5` makes a saturated pooler refuse a client after five seconds. The tests that talk to the database directly (nextest) are bound by `max_connections` alone: keep the sum of the pool sizes of the parallel tests below 97 when raising the test parallelism.

### Pooler parameters

The `Pooler` (`spec.pgbouncer.parameters`) must carry, and the deploy smoke check below must prove:

| Parameter | Value | Why |
| --- | --- | --- |
| `pool_mode` | `transaction` (`spec.pgbouncer.poolMode`) | a connection is held for a transaction only |
| `max_prepared_statements` | 200 | sqlx prepares statements at protocol level; 0 would break them |
| `track_extra_parameters` | `statement_timeout,lock_timeout,idle_in_transaction_session_timeout,plan_cache_mode` | the pool sends all three timeouts as startup options; PgBouncer refuses an untracked parameter in `options` with `unsupported startup parameter`, or, when `ignore_startup_parameters` lists `options`, drops it and leaves the timeout at 0 without an error; `plan_cache_mode` is reserved: the pool does not send it today, it is listed so that a later change can send it without a PgBouncer change |
| `ignore_startup_parameters` | `extra_float_digits` | must not list one of the three timeouts, which would drop it. CloudNativePG always adds `extra_float_digits,options`; `options` does no harm to a tracked parameter |
| `query_wait_timeout` | 5 | below `HTTP_REQUEST_TIMEOUT` (10 s): a saturated pool fails fast and the request does not queue for the default 120 s |
| `max_client_conn` | 400 | see the budget |
| `default_pool_size`, `reserve_pool_size`, `reserve_pool_timeout` | 20, 5, 3 | see the budget |
| `server_lifetime` | 3600 (default) | the sqlx pool recycles connections after 30 minutes, earlier |
| `idle_transaction_timeout` | 30 | pooler-side twin of the server backstop below |

Deploy smoke check: after every change of the Pooler, and after a deploy of the chart, run

```bash
PGOPTIONS='-c statement_timeout=1234' psql "$DATABASE_URL" -Atc 'SHOW statement_timeout'
```

through the pooler. It must print `1234ms`; `0` means the pooler ignores the startup option and the service runs without a statement timeout. Check `lock_timeout` and `idle_in_transaction_session_timeout` the same way. The compose pooler proves the check: `psql "host=127.0.0.1 port=6432 user=app dbname=app options='-c lock_timeout=1s'" -c 'show lock_timeout'` prints `1s`. Read the effective configuration with `SHOW CONFIG` on the pooler admin console.

**Deployment prerequisite, open until the platform applies it.** The pool sends `lock_timeout` and `idle_in_transaction_session_timeout` with `statement_timeout` as startup `options` of every connection (`crates/shared/infrastructure/src/persistence/pool.rs`). PgBouncer refuses or silently drops a startup parameter that it does not track, so a release of the service may be rolled out only to a Pooler whose `track_extra_parameters` lists all three (or an equivalent setting); otherwise every connection fails with `unsupported startup parameter in options`, or, on a Pooler of CloudNativePG, the service runs without its timeouts. This repository does not render the production Pooler, so nothing here can close this item: it is closed when the smoke check above prints the three values through the production Pooler. The server settings below are the backstop, and `ALTER ROLE app SET lock_timeout = '5s'` (CNPG `bootstrap.initdb.postInitApplicationSQL`) bounds a lock wait of the application login.

### Migrations use the primary

`DATABASE_MIGRATION_URL` must name the read-write service of the cluster (`<cluster>-rw`), never the pooler: the migrator holds an advisory lock for the whole run, which transaction mode cannot keep. The Helm Job builds the URL from the `<cluster>-app` Secret and refuses a host that names a pooler (`migrate.database.host`); the compose `migrate` service uses the database directly. Run it with `DATABASE_STATEMENT_TIMEOUT` of 60 seconds (`migrate.statementTimeout`) and a pool of one connection.

### Server parameters (CloudNativePG `postgresql.parameters`)

Required in production; the numbers assume a pod of 2 CPU and 4 GiB and SSD storage. Size them from the memory limit of the pod, not from the node.

| Parameter | Value | Rule |
| --- | --- | --- |
| `shared_buffers` | 1GB | 25 % of the memory limit |
| `effective_cache_size` | 3GB | 75 % of the memory limit |
| `work_mem` | 8MB | the budget is `work_mem` x sorts per query x active server connections (at most 75): keep it below memory / 4 / 75 |
| `maintenance_work_mem` | 256MB | for vacuum and index builds, times `autovacuum_max_workers` |
| `max_connections` | 150 | see the budget |
| `wal_compression` | `on` | less WAL for the replica and the archive, for a little CPU |
| `max_wal_size`, `min_wal_size` | 4GB, 1GB | a checkpoint by time (`checkpoint_timeout` 15min), not by size |
| `checkpoint_completion_target` | 0.9 | spreads the checkpoint writes |
| `random_page_cost` | 1.1 | SSD |
| `effective_io_concurrency` | 200 | SSD |
| `autovacuum_max_workers`, `autovacuum_naptime`, `autovacuum_vacuum_cost_limit` | 4, 15s, 1000 | the outbox and the mail tables churn: vacuum often and do not throttle it to the default 200 |
| `autovacuum_vacuum_scale_factor` | 0.05 | the default 0.2 lets a large table hold a fifth of its rows dead |
| `track_io_timing` | `on` | I/O time in `pg_stat_statements` and `EXPLAIN (BUFFERS)` |
| `shared_preload_libraries` | `pg_stat_statements`, `auto_explain` | CloudNativePG preloads the first; add the second. `pg_stat_statements.track` = `all` |
| `auto_explain.log_min_duration` | 1s | `log_analyze` on only with a `sample_rate` below 1 |
| `log_min_duration_statement` | 500ms | the slow-query log |
| `log_lock_waits`, `deadlock_timeout` | `on`, 1s | a lock wait longer than the deadlock timeout is logged |
| `log_autovacuum_min_duration`, `log_temp_files` | 1s, 0 | |
| `idle_in_transaction_session_timeout` | 60s | the server backstop for a client that opened a transaction and went away. No worker holds a transaction across network I/O: the outbox relay claims and marks in two short statements and the mail relay settles each delivery in single statements. Leave `idle_session_timeout` at 0: the pooler keeps server connections idle |

The compose `database` service sets the development counterparts (a 250 ms threshold, a 10 % `auto_explain` sample, `idle_in_transaction_session_timeout` 60 s, `shared_preload_libraries`). `CREATE EXTENSION pg_stat_statements` needs a superuser: `scripts/compose/postgres-init.sh` creates it for the development database, and CloudNativePG creates it in the application database from `bootstrap.initdb.postInitApplicationSQL`; a migration never does, the application login has no such right.

### Backups, replicas and failover

These are requirements of the production cluster, not features of the chart:

- At least two instances (`instances: 3` recommended with `minSyncReplicas: 1`): a primary and a replica that CloudNativePG promotes on failure. The service holds one read-write URL, so a failover shows as failed probes for the seconds of the promotion; the pool reconnects by itself. Pod anti-affinity must keep the instances on different nodes.
- Continuous archiving: `spec.backup` with the barman-cloud plugin (or `barmanObjectStore`) writing base backups and WAL to an S3-compatible bucket, for example Cloudflare R2, with credentials in a Secret and a retention policy (`retentionPolicy: 30d`). A `ScheduledBackup` takes a base backup daily. WAL archiving is what gives point-in-time recovery.
- A restore drill, at least every quarter and after a change of the backup settings: create a new `Cluster` with `bootstrap.recovery` from the bucket and a `recoveryTarget.targetTime` shortly before the latest backup, wait for it to be ready, run `SELECT count(*)` on `users` and `outbox_messages`, compare the latest `created_at` with the target, then delete the cluster. Record the elapsed time: it is the measured recovery time. Take a backup before a rollback (see Migrations and rollback).
- Alert when the last successful backup is older than 26 hours or when the WAL archive fails (`cnpg_pg_stat_archiver_failed_count` grows).

### Monitoring

Enable the PodMonitor of the cluster (`monitoring.enablePodMonitor: true`) and of the Pooler. Queries to run by hand, as a superuser or a member of `pg_monitor`:

```sql
-- Top statements by total time (the cumulative cost) and by mean time (the slow ones).
SELECT queryid, calls, round(total_exec_time) AS total_ms, round(mean_exec_time::numeric, 2) AS mean_ms, rows,
       left(query, 80) AS query
  FROM pg_stat_statements ORDER BY total_exec_time DESC LIMIT 10;
-- Long and idle-in-transaction sessions.
SELECT pid, application_name, state, now() - xact_start AS xact_age, wait_event_type, left(query, 80) AS query
  FROM pg_stat_activity WHERE xact_start IS NOT NULL AND now() - xact_start > interval '5 seconds'
 ORDER BY xact_age DESC;
-- Who waits for a lock, and who blocks them.
SELECT pid, pg_blocking_pids(pid) AS blocked_by, wait_event, left(query, 80) FROM pg_stat_activity
 WHERE cardinality(pg_blocking_pids(pid)) > 0;
-- Dead tuples.
SELECT relname, n_live_tup, n_dead_tup, last_autovacuum FROM pg_stat_user_tables ORDER BY n_dead_tup DESC LIMIT 10;
-- Replication lag, on the primary.
SELECT application_name, state, replay_lag FROM pg_stat_replication;
```

Alerts (the metric names are those of the CloudNativePG exporter and the pooler metrics; confirm them against the installed version):

| Alert | Expression | For |
| --- | --- | --- |
| Pool saturation | `cnpg_pgbouncer_pools_cl_waiting > 0` | 2m |
| Connections near the limit | `cnpg_backends_total / cnpg_pg_settings_setting{name="max_connections"} > 0.8` | 5m |
| Replication lag | `cnpg_pg_replication_lag > 30` | 5m |
| Long transaction | `cnpg_backends_max_tx_duration_seconds > 60` | 2m |
| Dead tuples | `cnpg_pg_stat_user_tables_n_dead_tup` of `outbox_messages` or `mail_deliveries` above 20 % of the live rows | 15m |
| Backup | no successful backup for 26 hours; `cnpg_pg_stat_archiver_failed_count` increasing | 10m |

### Runbook: the pool is saturated

Symptoms: requests fail with 503 after `DATABASE_ACQUIRE_TIMEOUT` or `query_wait_timeout`, `user_service_db_pool_*` shows every connection in use, the pooler shows `cl_waiting` above zero, the probe `Database is not available` reports a timeout.

1. On the pooler admin console run `SHOW POOLS;` and `SHOW CLIENTS;`: `cl_waiting` above 0 with `sv_active` equal to `pool_size` means that the servers are busy; `sv_active` low means the clients are stuck elsewhere.
2. On the database run the long-transaction and lock queries above. A session `idle in transaction` or a blocked `ALTER TABLE` queues the others: cancel it with `SELECT pg_cancel_backend(pid)`, and use `pg_terminate_backend(pid)` only for a session that stays.
3. Read the top statements by `total_exec_time`: a new or regressed statement is the usual cause. Fix the statement or the index, not the pool.
4. Check that the total of the client connections is within the budget (a role with a larger `database.maxConnections` than the table above, an HPA at its maximum with a rollout in progress).
5. Only when the servers are idle and clients still wait, raise `default_pool_size` within the server budget; never raise `max_connections` of the application pools first, it moves the queue and does not shorten it.
6. After the incident, check `SHOW statement_timeout` through the pooler again (the smoke check above).

### Lock order of the credentials and the sessions

Every transaction that writes the credentials of a user or revokes their sessions takes its locks in one order: the row of the user (`users`, `FOR UPDATE`), then the rows of the sessions ordered by id (`auth_sessions`), then the rows of the tokens (`auth_refresh_tokens`, `password_reset_tokens`). A password reset, a profile update that changes the password, the sign-out of every session, the deletion of an account and the replacement of the recovery codes start at the user row. A refresh (rotation), a reuse of a token in its grace window and the sign-out of one session start at the session row and never wait for the user row afterwards, so they cannot close a cycle with the others. Opening a session reads the user row `FOR SHARE` in its own transaction and stores the session only when the password is still the hash that was verified: a session that commits before a revocation is revoked by it, one that comes after it sees the changed password and is refused (answered as a wrong password), so no session survives a credential change. The changes that end the OAuth credentials of an account (a password reset, a password change, the sign-out of every session, a confirmed e-mail change) first add one to `users.credentials_epoch`, on the row they already hold, and then revoke the token rows. The token endpoint reads the account before it claims a refresh token or a code and reads it again, `FOR SHARE`, after it stored the new tokens; that read waits for an open change and holds no other lock. When the account differs (gone, another one at the address, a higher epoch) the stored tokens are revoked and the request is refused. An authorization code carries the account and the epoch it was issued under. While instances of an earlier release still run during a rolling update, a change that one of them makes raises no epoch, and a request that one of them serves does not compare it; they also write without the checks on the locked user row that the rest of this paragraph describes, so those races stay open until every instance runs the new release. The revocations of OAuth tokens lock the access-token rows in the order of their identifiers before they update them, so two revocations that share rows (by user, by client or by authorization code) cannot wait for each other. A rolling update leaves two cases open. A token created while instances of the earlier release run survives a change made by one of them until something else revokes it: repeating the sign-out of every session once all instances run the new release ends it. A refresh token or a code issued without an account id is matched by the e-mail address alone until it expires or is refreshed by a new instance. Turning the second factor on or off writes only its own columns, and it is refused when the password of the locked user row is no longer the one of the account the request read. A passkey registration and a social link store their row in a transaction that reads the user row `FOR SHARE` and compares the password hash, so neither outlives a password reset that runs beside it. A first password, a password change and an e-mail change are refused (403, sign in again) when the locked row no longer has the password or the address that the request checked. A link made by the verified address of a provider is stored only while the account still has that address; a password reset alone does not stop it, as it proves control of the same address. A passkey or a link that a removal would put back stays removed when the password changed meanwhile. An automatic link looks for a recorded unlink again inside its transaction. A second-factor setup and new recovery codes are stored only while the locked row has the password that the request read, and the sign-out of every session needs a session that is still open. A passkey sign-in or a second step that such a change overtakes is refused as a wrong password. Every profile update is refused when the password or the address of the locked row differs from the one it read, also one of the initials alone. An account change that is refused because the caller may not make it (no open or recent sign-in, an unconfirmed account, a wrong current password, a missing or locked second factor, another user's account) writes the audit line `auth.account.change_refused` with the user id of the caller and a fixed reason. These refusals write no such line: the ones that the session gate or the access rules answer before a use case runs; the update of another user's account through `PUT` or `PATCH /api/users/{id}` or `updateUser`, which the read of the record refuses first; a wrong second-factor code on `/api/2fa/confirm` and `/api/2fa/disable`, which writes `auth.2fa.failure`; and an account locked for wrong passwords, which writes `auth.lockout` instead. Revoking the credentials of an OAuth client disables the client and then revokes in batches, each its own transaction. When a run fails part way, repeat it, and repeat the revocation before the client is enabled again. A revocation of a client does not reach one kind of refresh token: a record that names no client, because it was written before the column of the migration `20271201000000_add_owner_to_oauth_refresh_tokens`, and whose access token is gone, so that the backfill `20271201000100` had nothing to copy. The disabled client cannot redeem it, but enabling that client again would, and a repeated revocation does not find it. No released version has written such a record: the column and its table first shipped together in `v2.10.0`, and no data of the PHP service was carried over. Only a database that ran a build from before that migration can hold one. There, before a client is enabled again, wait until `REFRESH_TOKEN_TTL` (`P1M` by default; the longest value that was configured) has passed since the last instance of the earlier build stopped, or check that `SELECT count(*), max(expiry) FROM oauth2_refresh_tokens WHERE client IS NULL AND access_token IS NULL AND NOT revoked AND expiry > now()` counts 0. A profile update writes only the columns it owns (initials, pending address and, when it changes the password, the password), so it never writes back a hash that a reset committed after the account was read.

### Table maintenance and retention

Nothing in PostgreSQL deletes a row by itself. The `reap` subcommand does it: the `reap` CronJob of the chart (`reap.schedule` in `values.yaml`, every 5 minutes, `concurrencyPolicy: Forbid`, so two runs never overlap) deletes the rows whose window has passed, in batches of 1000 rows per `DELETE`. Each batch is its own short transaction that locks the rows it picked with `FOR UPDATE SKIP LOCKED`, so it never waits for a row a writer holds, and a batch that deletes fewer rows than its size ends the table. A table that fails does not stop the others, and the run exits with a failure status that names it. Every run is a new pod that the pooler refuses until the network policies know its address, so the chart lets it try to connect for 10 seconds (`reap.databaseAcquireTimeout`). Every read rejects an expired row by its own predicate, so the reaper is housekeeping: a late run costs space, never correctness. `--before <RFC 3339 instant>` limits a manual run to the rows that ended before that instant (never in the future).

| Table | Rows deleted when | Window and where it is set |
| --- | --- | --- |
| `auth_refresh_tokens`, `auth_sessions` | `expires_at` has passed | none after expiry; a revoked row stays until its `expires_at` (up to 30 days with remember-me) |
| `pending_two_factor`, `passkey_challenges` | `expires_at` plus 1 hour | fixed one hour of grace (`STEP_GRACE`) |
| `password_reset_tokens`, `email_change_requests`, `confirmation_tokens` | `expires_at` has passed | none after expiry; a used token is deleted at its expiry like an unused one |
| `recovery_codes` | `used_at` plus 30 days | fixed (`SETTLED_RETENTION`); unspent codes stay |
| `mail_deliveries` | status `sent`, `skipped` or `failed` and `settled_at` plus 30 days | fixed (`SETTLED_RETENTION`); a `pending` mail is never reaped |
| `outbox_messages` | `published_at` plus the retention | `OUTBOX_PUBLISHED_RETENTION_DAYS`, default 14, range 1 to 365; an unpublished row is never reaped |
| `processed_messages` | `expires_at` has passed | `PROCESSED_MESSAGE_TTL_SECONDS`, default 604800 (7 days), range 1 to 31536000, read by `consume`, which stamps the row |
| `fallback_buckets`, `fallback_entries` | `expires_at` has passed | none after expiry; mostly written while the database stands in for Valkey, and in normal times the generations of the accounts and the marks of consumed social states |
| `signup_mail_recipients` | `expires_at` has passed | none: the end of the day in UTC that the row counts |
| `oauth2_access_tokens`, `oauth2_refresh_tokens`, `oauth2_authorization_codes` | `expiry` has passed | none after expiry |
| `users` (unconfirmed) | unconfirmed for `UNCONFIRMED_ACCOUNT_TTL` | default 2592000 (30 days), range 86400 to 31536000; removed through the account removal, at most 10,000 accounts per run |

Tables that no reaper clears: `oauth2_family_generations` (one row per user and OAuth client pair, removed with the account by `deleteUser` and by the reaper of unconfirmed accounts, never by age, because a missing row reads as generation 0; 200k rows are about 30 MB), `social_identity_unlinks` (removed with the user) and `signup_mail_days` (one row of a date and a number per day). `confirmation_tokens` is bounded by `UNIQUE (user_id)`.

The pace is not a limit: on a seeded copy, 300 batches of 1000 rows of `password_reset_tokens` (five indexes) took 2.0 seconds, about 6.6 ms per 1000 rows, and a backlog of 5M rows is about 35 seconds. A run that cannot finish inside the 5-minute slot is a signal to look at partitioning (below).

#### Storage parameters

Migration `20271221000100_tune_churn_table_storage` sets them (a transaction, `SHARE UPDATE EXCLUSIVE`, no rewrite, reversible). The default `autovacuum_vacuum_scale_factor` of 0.2 waits until a fifth of a table is dead: a million tuples on 5M password-reset tokens. The factors below start vacuum after about two percent.

| Table | `fillfactor` | `autovacuum_vacuum_scale_factor` | `autovacuum_vacuum_threshold` | Other |
| --- | --- | --- | --- | --- |
| `mail_deliveries` | 85 | 0.02 | 2000 | `autovacuum_analyze_scale_factor` 0.02 |
| `auth_refresh_tokens` | 85 | 0.02 | 5000 | |
| `pending_two_factor` | default | 0.0 | 2000 | a fixed threshold; the rows live about an hour |
| `users` | default | 0.05 | default | `autovacuum_analyze_scale_factor` 0.02 |
| `auth_sessions` | default | 0.02 | 5000 | |
| `password_reset_tokens` | default | 0.02 | 10000 | `autovacuum_vacuum_insert_scale_factor` 0.05 |
| `outbox_messages` | default | 0.02 | 5000 | `autovacuum_vacuum_insert_scale_factor` 0.02 |
| `processed_messages` | default | 0.02 | 5000 | |
| `oauth2_access_tokens`, `oauth2_refresh_tokens`, `oauth2_authorization_codes` | default | 0.02 | 5000 | |

A `fillfactor` of 85 leaves room on a page for the new version of an updated row, so an update that touches no indexed column is a HOT update (no new index entries, and the dead version is pruned in the page). Measured on PostgreSQL 19.0: mail claim and renew 0% to 87% HOT, refresh-token rotation 0% to 78%. It applies to pages filled after the change; existing pages keep their layout until the table is rewritten. These are table storage parameters, not session state, so they are safe behind the pooler. The cluster-wide defaults in [Server parameters](#server-parameters-cloudnativepg-postgresqlparameters) stay as the floor for every other table.

#### Checking bloat and the HOT ratio

Run as a superuser or a member of `pg_monitor`. Dead tuples and the last vacuum, worst first:

```sql
SELECT relname, n_live_tup, n_dead_tup,
       round(100.0 * n_dead_tup / greatest(n_live_tup + n_dead_tup, 1), 1) AS dead_pct,
       last_autovacuum, last_autoanalyze, autovacuum_count
  FROM pg_stat_user_tables ORDER BY n_dead_tup DESC LIMIT 15;
```

The share of updates that were HOT, for the tables that matter:

```sql
SELECT relname, n_tup_upd, n_tup_hot_upd,
       round(100.0 * n_tup_hot_upd / greatest(n_tup_upd, 1), 1) AS hot_pct
  FROM pg_stat_user_tables
 WHERE relname IN ('mail_deliveries', 'auth_refresh_tokens', 'pending_two_factor', 'users')
 ORDER BY n_tup_upd DESC;
```

A table that stays near 0% HOT after the migration has either old pages (fillfactor applies to new pages only) or updates that change an indexed column; compare with the index list before changing anything. The storage parameters that the table carries:

```sql
SELECT relname, reloptions FROM pg_class
 WHERE relname IN ('mail_deliveries', 'auth_refresh_tokens', 'password_reset_tokens', 'outbox_messages');
```

What to do with the numbers: `dead_pct` above 20% on `outbox_messages` or `mail_deliveries` for 15 minutes is the alert of the Monitoring table; read `last_autovacuum` first. A vacuum that never finishes or is always old points to a long transaction that holds the xmin horizon (see the long-transaction query in Monitoring) and not to the settings. The statistics are cumulative since the last `pg_stat_reset()` or crash recovery, so compare two readings a day apart instead of reading the absolute ratio.

#### Partitioning: not warranted

On the seeded volumes the largest churn table, `password_reset_tokens`, holds 5M rows (1.9 GB) and is cleared at 6.6 ms per 1000 rows; the outbox at 100 events per second with 14 days of retention is about 120M rows, which batched deletes plus the settings above handle. A block-range index on `outbox_messages (occurred_at, published_at)` was tried and rejected: the reaper batch went from 1.3 ms to 71 ms because the `published_at < cutoff LIMIT` pick with `SKIP LOCKED` cannot use it.

Revisit partitioning when a churn table passes about 100M rows, daily churn passes about 20M rows, vacuum cannot keep `n_dead_tup` under about 20% of the table, or the reaper regularly misses its 5-minute slot. The design then is to partition `outbox_messages` and `processed_messages` by day and drop partitions instead of deleting rows; the unique `(id, event_type)` key would have to include the partition key, which is a design change and not a tuning step. The review behind these numbers is `specs/621-rust-rewrite/dba-review.md`.

## Logs and request ids

`serve` writes one JSON object per line on stdout and nothing else on stdout or stderr. The other commands write plain text. Keys:

| Key | Present | Content |
| --- | --- | --- |
| `timestamp` | always | RFC 3339, UTC, microseconds |
| `level` | always | `ERROR`, `WARN`, `INFO`, `DEBUG` or `TRACE` |
| `message` | always, but for the [audit lines](#audit-lines) | fixed text from the list below |
| `target` | always | Rust module path, or `auth_audit` for the [audit lines](#audit-lines) |
| event fields | per message | flattened into the top level |
| `span` | inside a request | the innermost open span: `{"name":"http.request","http.request.method":…,"http.route":…,"url.path":…,"request_id":…}`, or a span opened inside the request |
| `spans` | inside a request | every open span, outermost first; the first element is always the `http.request` span with the `request_id` |

Fixed messages:

| Message | Level | Fields | Meaning |
| --- | --- | --- | --- |
| `invalid configuration` | ERROR | `variable`, `reason` | one entry per problem; `serve` then exits with status 2 |
| `listening` | INFO | `addr`, `env`, `version` | start-up marker |
| `request completed` | INFO | `http.response.status_code`, `duration_ms` | the access log, exactly one per request, `/ping`, 404 and 405 included |
| `request failed` | ERROR | `error` | the error chain behind a 5xx problem |
| `panic` | ERROR | `panic` | message and location; the request gets a 500 problem and the process keeps running |
| `health probe failed` | WARN | `dependency`, `cause` | see the health-probe runbook |
| `event publication failed` | ERROR | `event_name`, `event_id`, `error` | one per failing subscriber, `error` is the whole error chain joined by a colon and a space; the request still succeeds |
| `shutdown signal received` | INFO | `signal` | start of the shutdown sequence |
| `grace period elapsed, forcing shutdown` | WARN | `grace_period` | `serve` then exits with status 1 |
| `stopped` | INFO | none | `serve` then exits with status 0 |
| `serve failed` | ERROR | `error` | bind or runtime failure; `serve` then exits with status 1 |

Lines written outside a request (start-up, shutdown) carry no request span; the HTTP and broker client libraries may write a few start-up entries at `debug` level inside spans of their own.

The level filter is `LOG_LEVEL`. It takes `tracing_subscriber::EnvFilter` directives: a level such as `debug`, or per-target levels such as `info,sqlx=warn`. An invalid directive is a configuration error. The channel `auth_audit` is written at `info` whatever the directives say. A filter above `info` switches the `http.request` span off, so that no line, an audit line included, has the `trace_id` and `request_id` of its request. Request and response bodies, request headers, and `DATABASE_URL` are never logged, but for three values taken from headers: the request id, the `trace_id` of `traceparent`, and the client address in the audit lines.

### Audit lines

The channel `auth_audit` gets one line for each authentication event, written while the request runs (a password-reset request right after its answer). `target` and `channel` are `auth_audit`, and there is no `message`. A line holds these fields and no others besides the common keys; an empty one is left out:

| Field | Content |
| --- | --- |
| `event` | the name of the event, see below |
| `user_id` | the account, when it exists |
| `account_ref` | when the line does not name an account: `sha256(APP_SECRET ":" address)`, never the address itself. Mostly no account has the address; but a password sign-in that meets a lock, and a passkey sign-in with an unknown passkey, write it for an existing account too |
| `session_id` | the session, when one is involved |
| `client_ip` | the address of the client that sent the request, when it is known |
| `reason` | a fixed word, for example `invalid_credentials` |
| `trace_id` | the trace of a request with a valid `traceparent` |

| Event | Written when |
| --- | --- |
| `auth.signin.success` | a session was opened, also by a sign-up with a passkey |
| `auth.signin.failure` | a sign-in with a password or a passkey failed; a refused social sign-in writes no such line |
| `auth.lockout` | a sign-in, or the check of the current password before a change, met or set the lock of an account |
| `auth.token.refresh` | a refresh token was exchanged |
| `auth.token.refresh.reuse` (level `ERROR`) | a superseded refresh token came back, and its session ended |
| `auth.2fa.success`, `auth.2fa.failure`, `auth.recovery_code.used` | a code was accepted or refused, or a recovery code used, at a sign-in or when the second factor was switched on or off. A code that confirms another change writes none of them: a wrong one gives `auth.account.change_refused`, an accepted one no line, also when it was a recovery code |
| `auth.password_reset.requested`, `auth.password_reset.completed` | a reset was requested for an existing account, or completed |
| `auth.session.revoked` | a sign-out ended one or more sessions, or a change of the password, the address or the second factor ended the sessions that it has to end, also when there was none; a password reset and the deletion of an account write no such line |
| `auth.passkey.registered`, `auth.passkey.removed` | a passkey was added to an existing account, or removed |
| `auth.account.change_refused` | a caller may not make a change of an account; `reason` says why. Not written for a lock met at the current password (`auth.lockout`), a wrong code when the second factor is switched on or off (`auth.2fa.failure`), invalid input, a limit of mails, the removal of the last way to sign in, or a user or passkey that does not exist |

`client_ip` of `auth.token.refresh.reuse` is the address that sent the old token. That is the thief or the owner, so do not block it before you have read the `auth.token.refresh` lines of the same `session_id`.

### Request ids

The header is `x-request-id`. An inbound value is accepted when it matches `^[A-Za-z0-9._-]{1,128}$`; any other value is dropped and a UUID is generated. The id is echoed on every response, including 404, 405, panic and timeout responses, and it is the field `request_id` of the first element of `spans` of every log line of the request, also of the lines written inside a span the request opened. To follow one request:

```sh
docker compose logs --no-log-prefix app | jq -c 'select(any(.spans[]?; .request_id == "<id>"))'
```

A client that reports a problem should quote the `x-request-id` of the response; the bug-report template asks for it.

## Shutdown sequence

1. At t = 0 the process receives SIGTERM or SIGINT and logs `shutdown signal received`. The listener closes: new connections are refused within about 10 milliseconds. In-flight requests continue.
2. When the last in-flight request has completed, the process logs `stopped` and exits with status 0. An idle service exits within 2 seconds. When the connections are done, the process also waits, within the same grace period, for the password-reset tokens that are still being stored after their `204`.
3. At t = `SHUTDOWN_GRACE_PERIOD` (default 10 seconds) with a connection still open, the process logs `grace period elapsed, forcing shutdown` at `WARN`, drops the remaining connections and exits with status 1 within 2 seconds.

An exit status 1 after a deployment therefore means that at least one request was cut off by the end of the grace period. Check the access log for requests that did not log `request completed`, and consider raising `SHUTDOWN_GRACE_PERIOD` or lowering `HTTP_REQUEST_TIMEOUT` (default 10 seconds). A bind failure or runtime failure also exits with status 1 and logs `serve failed`. Status 2 is always an invalid configuration.

Set the orchestrator's termination timeout to at least 15 seconds, so that SIGKILL does not arrive before the grace period ends. The container healthcheck runs `["/app/service", "healthcheck"]` (the image has no shell) every 10 seconds with a timeout of 3 seconds and 3 retries; it probes `/ping` on the address in `APP_HOST` (the loopback address when `APP_HOST` is `0.0.0.0` or `::`, as in the image), so a service bound to one specific address is probed on that address.

## Workers: consume, dead letters and redrive

`service consume` reads `KAFKA_EVENTS_TOPIC` and `<topic>.retry` as the group `KAFKA_CONSUMER_GROUP`, with manual offset commits: a record is committed once it was applied, skipped, retried or parked, so delivery is at least once. The log table `processed_messages` makes a second delivery of an `(event_id, event_type)` a no-op; a message that a worker is handling is leased for `PROCESSED_MESSAGE_LEASE_SECONDS`, and an applied message is remembered for `PROCESSED_MESSAGE_TTL_SECONDS`. A handler that fails with a transient error is published to `<topic>.retry` with `x-attempts`, waits what is left of `KAFKA_RETRY_DELAY_MS` since it was written there before its next attempt (the records of one poll share that wait, and a stop cuts it short), and after `CONSUMER_MAX_ATTEMPTS` attempts, or at once for a permanent error or a record that is no envelope, it is parked in `<topic>.dlq` with `x-error-class`, a scrubbed `x-error-message` (no addresses, no tokens, at most 200 characters), `x-attempts`, `x-original-topic` and the `x-source-topic`, `x-source-partition` and `x-source-offset` of the failed record. A dead letter the broker refuses, for example as too large, is parked again without its value, with `x-payload-omitted` giving the size in bytes; if the broker refuses that too, the record is committed past, logged and counted in `user_service_consumer_messages_dropped_total` (alert `UserServiceDeadLettersDropped`). The copy without the value also leaves out the headers of the producer and a key or identity header above 256 bytes. A record another worker holds goes back to `<topic>.retry` without using an attempt. Create the `.retry` and `.dlq` topics together with the events topic.

`service redrive --topic user.events.v1 --limit 50 --dry-run` lists the dead letters of `user.events.v1.dlq`; without `--dry-run` it publishes them again to the original topic with the same `x-event-id` and `x-event-type` and a fresh attempt count, and commits what it published for the group `<KAFKA_CONSUMER_GROUP>.redrive` batch by batch, once the broker confirmed the publishes, so a second run continues behind them, also after a run that was stopped. A run reads only what the dead-letter topic held when it began, so a record that fails again is left for the next run. A dead letter with `x-payload-omitted` cannot be republished: its line shows `payload_omitted=<bytes> source=<topic>[<partition>]@<offset>`, and the run commits past it, logs that place and counts it as skipped, so list with `--dry-run` and take the value from the source topic first. A run that is killed between a publish and its commit publishes that batch again. A dry run commits nothing. A redrive leaves its group when it ends, so the next run gets the partitions at once; a run that gets none fails instead of reporting 0.

When the group holds no committed offset and the dead-letter topic has records, a read starts at the oldest record, so `redrive` refuses to publish unless `--from-oldest` is given (the dry run says so). That is the case on the first redrive of a cluster, and after the broker dropped the offsets of the idle group.

**Platform requirement: `offsets.retention.minutes`.** The brokers must keep the offsets of an empty consumer group longer than the dead-letter topic keeps records: more than 43200 (30 days); the local compose broker sets 50400. The broker default of 7 days drops the progress of `<group>.redrive` while the records it republished are still in the topic, which counts them as waiting again.

A republished event is a no-op only while `processed_messages` remembers it (`PROCESSED_MESSAGE_TTL_SECONDS`, 7 days by default). After that the subscribers run again.

The loops of `outbox-relay` and `consume` touch the file `WORKER_HEARTBEAT_FILE` once per round (`outbox-relay` only once the brokers have answered it since its start). Use `["/app/service", "healthcheck", "--worker"]` as the liveness probe of a worker container: it exits with 1 when the file is missing or older than `WORKER_HEARTBEAT_MAX_AGE_SECONDS`. Keep the age limit above the longest handler, because only a poll, the start of each record and the wait before a retry (every 5 seconds) beat the file, not a handler that is running. A worker exits with status 1 when the log table or the broker fails while it retries or parks a message; the supervisor restarts it and the uncommitted records come again.

### Account notifications

The subscriber `account_notifications` of `service consume` turns the account events of `user.events.v1` into the records that notification-service reads from `KAFKA_NOTIFICATION_TOPIC` (`notifications`). It appends each record to the outbox table in the same step, so `outbox-relay` publishes it with the key of the user id; a redelivered event appends nothing, because the envelope id is the UUID v5 of the event id and the notification type. The envelope is the one of the PHP service: `{"id","type","occurredAt","userId","data"}`, at most 64 KiB, with `data` holding a `code` and, for some types, `params`, and never an address, a name or a secret.

| Event | `type` | Written when |
| --- | --- | --- |
| `password.changed` | `user.account.password_changed` | always |
| `user.password_reset_confirmed` | `user.account.password_reset` | always |
| `email.changed` | `user.account.email_changed` | the new address was confirmed; a request for a change writes nothing |
| `user.updated` | `user.account.name_changed` | `fullNameChanged` is true; an update without a change writes nothing |
| `user.two_factor_enabled`, `user.two_factor_disabled` | `user.account.two_factor_enabled`, `user.account.two_factor_disabled` | always |
| `user.all_sessions_revoked` | `user.account.all_sessions_revoked`, `params` `reason` and `revokedCount` | at least one session was revoked and the reason is not `password_change` |
| `oauth.social_identity_linked`, `oauth.social_identity_unlinked` | `user.account.social_identity_linked`, `user.account.social_identity_unlinked`, `params` `provider` | always |
| `user.passkey_registered`, `user.passkey_removed` | `user.account.passkey_registered`, `user.account.passkey_removed` | always; `data` holds the code only |
| none: the check of a second-factor code queues the record itself | `user.account.two_factor_locked`, `params` `lockSeconds` | the wrong code that locks the second factor of the account (`TWO_FACTOR_LOCKOUT_MAX_ATTEMPTS`); once per lock |

`ACCOUNT_NOTIFICATIONS_ENABLED=false` (the default) is a kill switch: the subscriber still consumes the events and writes nothing. Keep it off until notification-service filters by `userId`. A queue failure is a transient error of the message (retried, then parked in the dead-letter topic); a request never waits for it. The social link and unlink codes and the passkey codes are an addition of the rewrite: PHP told the owner of the social changes by e-mail only and wrote nothing for a registered or removed passkey (PHP had no way to remove one).

## Sign-up: consent and the daily mail limits

**The accepted privacy version.** `POST /api/users` and the mutation `createUser` take the optional field `acceptedPrivacyVersion`. The service stores the version and its own time with the account (`users.privacy_version`, `users.privacy_accepted_at`): no address of the client, no browser data, and no value of it in a log, an event, a metric or an answer. A deletion of the account deletes both with the row. An account without them was made without the field, by a batch, a passkey sign-up or a social sign-in: these ways record no consent.

`PRIVACY_POLICY_VERSIONS` lists the versions that may be accepted. Order of a new version: add it to the list, roll the service out, then let the website or the CRM send it, and take the old one out once no client sends it. A version that is not in the list is refused: `422`, a violation of `acceptedPrivacyVersion` with the code `PRIVACY_VERSION_UNKNOWN` (REST: `violations[].propertyPath`; GraphQL: `extensions.code` `VALIDATION_FAILED` and `extensions.violations[].path`), and no account is made.

The service has no export of the data of a person. When a person asks for theirs, an operator reads these two columns with the rest of the row:

```sh
psql "$DATABASE_URL" -c "select id, email, initials, confirmed, created_at, privacy_version, privacy_accepted_at from users where id = '<user id>'"
```

**The daily limits of the sign-up mails.** The plan of the mail relay sends 300 mails a day for everything ([platform.md](platform.md)), so four limits keep mails for password resets and security notices. REST answers `429` with a `Retry-After` for each. GraphQL answers the limits for all clients, for one recipient and for one account as an error of the mutation (HTTP 200, `extensions.code`, no wait), and the limit for one client as the same problem document as REST (for an address change it is an error of the mutation, too).

| Limit | Default | Code | Where it is counted |
| --- | --- | --- | --- |
| All clients, per day in UTC | `SIGNUP_MAIL_DAILY_LIMIT` = 200 | `SIGNUP_DAILY_LIMIT_REACHED` | table `signup_mail_days` (one row a day, a date and a number), in the transaction that orders the mail: a sign-up that fails takes no mail, and parallel ones never pass the limit |
| One recipient, per day in UTC | `SIGNUP_MAIL_RECIPIENT_DAILY_LIMIT` = 5 | `SIGNUP_RECIPIENT_LIMIT_REACHED` | table `signup_mail_recipients`, in the same transaction. The row holds an HMAC of the day and the address (trimmed, in lower case) under `MAIL_PAYLOAD_ENCRYPTION_KEY`, never the address, and the reaper removes it after the day. It outlives a deletion of the account, so that a new sign-up does not start at zero |
| One client address (an IPv6 `/64`) | `SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS` = 20 in `SIGNUP_MAIL_IP_RATE_LIMIT_INTERVAL` = 1 day | `SIGNUP_CLIENT_LIMIT_REACHED` | a token bucket in Valkey under a hashed key. It counts requests, refused input included, and refills evenly, so a client that starts with a full bucket gets up to about 40 in its first 24 hours. An address change takes a token of the same bucket |
| Address changes of one account | `EMAIL_CHANGE_USER_RATE_LIMIT_MAX_REQUESTS` = 3 in `EMAIL_CHANGE_USER_RATE_LIMIT_INTERVAL` = 1 day | `EMAIL_CHANGE_LIMIT_REACHED` | a token bucket in Valkey under a hashed key of the account, so that a new address does not start at zero. It is taken after the password is checked and before a second-factor code is checked, so a wrong code uses up a change and a missing one does not. The two limits in PostgreSQL are checked when the change is stored, after the code: a refusal by one of them has spent the code and one of these changes |

A sign-up, each account of a batch, a sign-up with a passkey and a resend of the confirmation order one mail each. A requested address change takes three from the day: the mail to the new address, the notice to the present one, and in advance the notice of the completed change, which is therefore never refused. Only the mail to the new address, which the caller chooses, counts for a recipient. Without the limits one account could use up the plan with address changes in ten minutes; with them one client orders at most about 120 of these mails in a day, so one address cannot use up the 200 of everybody alone. Several can: an IPv6 line with a `/56` holds 256 networks of `/64`, and ten of them with 20 sign-ups each reach the 200. Then the limit for all clients still protects the rest of the plan, but nobody can sign up until midnight UTC. A batch needs a service token and is not counted by the limit for one client; one that does not fit into the day is refused as a whole. Password resets and their notices are never counted or stopped.

The limits do not know that two spellings reach one mailbox (`ann+1@…`, dots in a Gmail address): each counts as its own recipient. Password resets have limits of their own by the hour (`PASSWORD_RESET_RATE_LIMIT_*` for an address, `PASSWORD_RESET_IP_RATE_LIMIT_*` for a client) and none for the day, so the mails that the limits here leave free are a reserve and no guarantee.

Each environment counts on its own. An environment that shares a mail plan with another one needs a smaller limit. During the rollout of the first version with the limits, the instances of the old version send mails that nobody counts. A rollback to an older version refuses a REST sign-up that sends `acceptedPrivacyVersion` (an unknown member is a `400`), so let the clients stop sending it first.

While Valkey does not answer, the database counts the limits for one client and for one account, as it does for every rate limit ([Valkey lost](#valkey-lost)). Only when the database does not answer either, a sign-up, a resend and an address change get `503` with a `Retry-After`: they are refused and not let through, because a client could otherwise use up the day. The limits for all clients and for one recipient do not need Valkey and never open. The alerts [UserServiceSignupMailsNearLimit](runbooks/UserServiceSignupMailsNearLimit.md) (80 percent) and [UserServiceSignupMailsUsedUp](runbooks/UserServiceSignupMailsUsedUp.md) watch the limit for all clients.

## Transport security, Kafka ACLs and the gateway network

**Cleartext is refused in production** (SEC-08, SEC-17). `service serve` and every worker command refuse to start with `APP_ENV=prod` when a connection they use is not encrypted: `DATABASE_URL` without `sslmode=require`, `verify-ca` or `verify-full`; `VALKEY_URL` or `VALKEY_LOCKOUT_URL` with `redis://`; `SMTP_ENCRYPTION=none`; `KAFKA_SECURITY_PROTOCOL` `plaintext` or `sasl_plaintext`; an `http://` `AVATAR_S3_ENDPOINT` with the s3 driver. There is no switch for it. The production values of the chart (`values-prod.yaml`) set `KAFKA_SECURITY_PROTOCOL=sasl_ssl` with `SCRAM-SHA-512` on the TLS listener (9093, also the `networkPolicy.egress.kafka` port), `SMTP_ENCRYPTION=starttls` on port 587; the sealed `DATABASE_URL` and `VALKEY_URL` of the environment must carry `sslmode=require` (or stricter) and `rediss://`. The platform must offer these listeners: the brokers a TLS listener with SASL, Valkey a TLS port, the SMTP relay STARTTLS, PgBouncer and PostgreSQL TLS. Adapt `KAFKA_BOOTSTRAP_SERVERS` and the port of the policy when the platform names them otherwise. `docker-compose.prod.yml` defaults `KAFKA_SECURITY_PROTOCOL` to `ssl` and `SMTP_ENCRYPTION` to `starttls`; its `DATABASE_URL` and `VALKEY_URL` come from the environment file and must follow the same rules. `service migrate` reads `APP_ENV` as well (default `prod`) and applies the same `sslmode` rule, and the development-password rule, to the URL it uses (`DATABASE_MIGRATION_URL`, else `DATABASE_URL`); the chart sets `APP_ENV` and `sslmode=require` in the migrate Job (`migrate.database.sslMode`, which prod restricts to `require`, `verify-ca` and `verify-full`). `docker-compose.prod.yml` takes a separate, direct `DATABASE_MIGRATION_URL` for its `migrate` service. **One exception:** `FEATURE_FLAGS_OFREP_URL` is not checked for TLS; `values-prod.yaml` uses `http://` for the in-cluster flag relay (see the note under the timeouts table), and that is the only cleartext connection left in production.

**Kafka ACLs.** The topics are in `deploy/kafka/topics.yaml`; the rights are in `vilna-service.kafka` of `deploy/chart/values.yaml`, which the chart applies in the namespace of Kafka once it is switched on ([platform.md](platform.md#switching-on-kafka)); do not grant them by hand on the platform. They were tried on a local Kafka 4.3.1 that denies by default, with `outbox-relay`, `consume` and `redrive`, but not on the broker of the platform; writing to the retry topic was not part of that trial. This list says what each right is for. The principal is `KAFKA_SASL_USERNAME` (`User:user-service`):

| Resource | Operations | Used by |
| --- | --- | --- |
| topic `user.events.v1` | `Write`, `Describe` | `outbox-relay`, `redrive` (back to the original topic) |
| topic `notifications` | `Write`, `Describe` | `outbox-relay` (the records of `account_notifications`) |
| topic `user.events.v1` | `Read`, `Describe` | `consume` |
| topic `user.events.v1.retry` | `Read`, `Write`, `Describe` | `consume` |
| topic `user.events.v1.dlq` | `Read`, `Write`, `Describe` | `consume` (parks), `redrive` (reads) |
| group `user-service` and `user-service.redrive` (`KAFKA_CONSUMER_GROUP` and `<group>.redrive`; one prefixed ACL on `user-service`) | `Read` | `consume`, `redrive` |

There is no right on the cluster: the start check of `outbox-relay` lists the topics, which needs only `Describe` on them, and `Describe` on the cluster would also show the topics and groups of other services.

**Topics belong to the platform.** The service has no right to create a topic. The chart declares the topics of `deploy/kafka/topics.yaml` in `vilna-service.kafka`; in the namespace of Kafka it renders a Job that creates them with the admin credentials of the platform and the replication factor of the environment ([platform.md](platform.md#switching-on-kafka)). The compose service `kafka-init` creates them for the local broker only. They must exist before the first release: `consume` and the relay fail on a missing topic.

**The gateway network** (SEC-09). The chart refuses to render with `appEnv` `prod` or `test` unless `config.GATEWAY_TRUSTED_CIDRS` is set, because without it the service reads the address of the gateway as the client address and every rate limit acts on the gateway. `values-prod.yaml` and `values-test.yaml` set `10.42.0.0/16`, the default pod network of k3s, where the gateway pods of the namespace `api-gateway` (test: `api-gateway-test`) run; only they reach the API port (`networkPolicy.ingress.gateway`). It is a placeholder that the deployer must check: replace it with the pod CIDR of the gateway when the cluster uses another network, and narrow it to the gateway pods when the CNI gives them a range of their own (`kubectl -n api-gateway get pods -o wide`).

**The CORS origin.** With `appEnv` `prod` or `test` the chart also refuses to render unless `config.CORS_ALLOW_ORIGIN` is an anchored pattern (`^…$`) that names literal origins only, such as `^https://app\.vilnacrm\.com$` or `^(https://app\.vilnacrm\.com|https://admin\.vilnacrm\.com)$` (every dot escaped; no class, wildcard or repetition), and that matches `frontendBaseUrl`. The chart also refuses a listed origin that is a neighbour of the frontend it probes for (a longer host or name, plain http, `null`, `origin.invalid`, one other name of the same top-level domain); whether every other listed origin is yours is not something it can check. The default of the service stays closed: it allows no origin.

**Implicit consent** (SEC-14). `OAUTH_AUTHORIZE_IMPLICIT_CONSENT=1` makes the authorization endpoint grant every request of a signed-in user without a consent screen. Production refuses to start with it; the test environment of the cluster (`appEnv: test`) and the compose QA stack keep it because their end-to-end scenarios have no consent screen to click.

## OAuth clients: grants

A client in `oauth2_clients` may use only the grants in its `grants` column (a JSON list of `authorization_code`, `client_credentials` and `refresh_token`). An empty list, `[]`, or NULL means **no grant at all**: the authorization endpoint and the token endpoint refuse such a client with `invalid_client`. The PHP service (League) treated an empty list as every grant; the Rust service does not, and no migration fills the column in, so nothing is granted implicitly.

Before an upgrade, list the clients that have no grants and set the ones they need:

```sql
SELECT identifier, name FROM oauth2_clients WHERE grants IS NULL OR grants = '[]'::jsonb;
UPDATE oauth2_clients SET grants = '["client_credentials"]'::jsonb WHERE identifier = '<client id>';
```

`service register-oauth-client --name <name>` creates or updates one confidential client with the grant `client_credentials` and the scopes of `--scopes` (`email` by default). It reads the identifier and the secret (at least 32 random characters) from `REGISTER_CLIENT_ID` and `REGISTER_CLIENT_SECRET`, stores only the digest, leaves a switched-off client off and refuses an identifier that belongs to a client with another name. In TEST the Job `gate-client` of the chart runs it for the client of the gate.

A client that is created by SQL, by the `seed-oauth-client` command of the fixtures image (test, Schemathesis and load environments only) or by a test fixture names its grants in the statement. The list of scopes keeps its meaning: an empty list allows every scope.

`POST /api/users/batch` needs the role `ROLE_SERVICE` and the scope `users:create` in the access token. A service asks for it with `scope=users:create` at `POST /api/oauth/token`; a request without a `scope` gets `email` only, and a service token without `users:create` is refused with 403 and `WWW-Authenticate: Bearer error="insufficient_scope", scope="users:create"`. A client whose list of scopes is not empty must list the scope before it can have it:

```sql
UPDATE oauth2_clients SET scopes = scopes || '["users:create"]'::jsonb
WHERE identifier = '<client id>' AND scopes <> '[]'::jsonb AND NOT scopes @> '["users:create"]'::jsonb;
```

When an authorization code is redeemed a second time, the token endpoint answers `invalid_grant` and revokes the refresh tokens that were issued from the code, the tokens rotated from them and their access tokens (RFC 6749 section 4.1.2, RFC 9700 section 4.5). The link is `oauth2_refresh_tokens.authorization_code`; a token that was issued before the column existed has none and is not revoked this way.

## Canary release and post-deploy gate

The Helm chart (`deploy/chart/`) runs the web workload as an Argo Rollout (`rollout.enabled`, on by default; `values-local.yaml` turns it off and renders the plain Deployment, because a local cluster has no Argo Rollouts). The pod, the Service, the HPA and the PDB are the same for both kinds: the HPA scales the Rollout, and the PDB and the Services select the pods by the same labels. A canary Service (`<release>-user-service-web-canary`) selects the pods of the new ReplicaSet only. The canary never drops capacity (`maxUnavailable: 0`), and the schema is expand-only, so a rollback reverts no migration: the `migrate` Job of the older release accepts the newer ones (see [Migrations and rollback](#migrations-and-rollback)).

`rollout.canary.steps` are `setWeight`, `pause` and `analysis: <name>` steps and must end at `setWeight: 100`. Two AnalysisTemplates exist, and a failed analysis aborts the Rollout, which returns to the stable version:

| Template | What it runs | Aborts when |
| --- | --- | --- |
| `canary-smoke`, provider `job` | a Job with `tests/deployed-smoke/read-only.js` (k6, GET requests only) against the canary Service | a check fails, or the Job exceeds `analysis.smoke.deadlineSeconds` |
| `canary-smoke`, provider `prometheus` | three queries over the canary pods: they are scraped, hold or are opening a connection to the database, and Valkey answers them. It calls no endpoint | a query gives another answer, or none |
| `canary-health` | Prometheus queries over the canary pods only (`<rollout>-<pod-template-hash>-*`): `up`, the share of 5xx answers, the use of the database pool, and the breaker of Valkey | a pod is down, 1 % or more of the answers are 5xx, the pool is 90 % full, or a pod does not reach Valkey. The failure counters of the workers are alerts, not part of this check. Without requests to the canary there is no share, which passes |

`analysis.prometheus.address` is required. Production runs both analyses; the test environment runs `canary-smoke` in a short canary. Both use the provider `prometheus`, because the platform refuses a Job of the Rollouts controller ([platform.md](platform.md)).

After a TEST deploy (`gate.enabled`), PostSync Jobs run against the stable Service, each with a deadline and one attempt, and a failed or late Job fails the sync: `smoke` (`account-lifecycle.js`: registers its own account, reads the confirmation token from the mail catcher, signs in, uploads and deletes a picture, resets the password, signs in with the new one and deletes the account), `schemathesis` (the OpenAPI snapshot, `GET` operations only, so it creates nothing; `schemathesis.toml` keeps it below the rate limits of the service, so it takes about 11 minutes) and `k6-smoke` (`load-smoke.js`: the scenarios `health`, `signin`, `getUser`, `refreshToken` and `oauth` with its own account, which it deletes again, p95 under 500 ms, no failed request). The `k6-smoke` Job needs a Secret of the release namespace (`gate.lanes.k6-smoke.oauthClientSecret`, in TEST `user-service-smoke-oauth-client`) with the keys `client-id` and `client-secret` of a confidential OAuth client with the `client_credentials` grant; without it the Job does not start and the sync fails. The Secret is sealed under `sealedSecrets.smokeClient`; the Job `gate-client` registers the client from it before the first lane (`gate.lanes.k6-smoke.registerClient`). On the VilnaCRM platform the labels of the pods open their network paths; elsewhere the chart gives the gate and analysis pods a NetworkPolicy of their own. `make check-gate-lanes` fails when a lane is removed from `tests/deployed-smoke/lanes.txt`, when the chart defines a Job that the list does not name, and when the copies of the scripts under the chart's `files/` are stale. The k6 scripts first wait up to 30 seconds for the service, because the network policies let a new pod in only a moment after its start. The deployed suite is a subset and never replaces a full suite.

### Names of the hook Jobs

The names of the migrate Job, of the Job `gate-client` and of each gate Job end in 10 hexadecimal digits, for example `user-service-migrate-2c1d64ed06`: a hash of the chart version, all values, the manifest and, for a gate Job, the mounted scripts. Another release gives other names, the same release the same ones. Argo CD 3.6 finds the result of a hook by its name, in a cache that is about 0.1 seconds late. With a fixed name it can read the Job of the sync before, and a release counts as good although its migration failed ([bootstrap-infrastructure#923](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/issues/923)). Find the Jobs by the label `app.kubernetes.io/component`: `migrate`, `gate-client` or `gate`. The Job that applies the topics in the namespace of Kafka comes from the library chart; its name, `provision-user-service-<hash>`, is new with each release too. The Job of the [check through the gateway](platform.md#the-check-through-the-gateway) is named the same way.

By which Job Argo CD can judge a sync:

- **A new release**: only by its own, because no Job had this name before.
- **The same release again, or a rollback to it, after a sync that succeeded**: by its own. Argo CD deletes the Jobs at the end of that sync, so only a sync that starts in the next few seconds, before they are gone, can still be judged by an old Job, or hang.
- **The same release again after a sync that failed or was cancelled, also an automatic retry**: by its own, or by a Job of that sync, which is still there. If the old Job failed, the new sync can be refused too, which is safe: sync once more. If the old Job had completed, the new sync can pass on it, and Argo CD then deletes the new Job, even while it runs. To be sure, delete the old Jobs before the new sync (the command is below).

So after a full sync, `Succeeded` means that Jobs with this image, these values and these scripts completed, but in the last two cases not always the newest ones. A sync of selected resources, or with the strategy `apply`, runs no hook at all: do not release that way.

A failed Job stays with its log, and with it the Jobs of that sync that had succeeded, until the next sync of the same release or for `ttlSecondsAfterFinished` (one hour). All Jobs count in the quota of the namespace (`count/jobs.batch`), also finished ones and up to five of the reaper CronJob. A release needs five in test. When the quota is full, the next release is refused with `exceeded quota`, and the reaper cannot start either. To make room, read the logs, check that no sync runs (the command also deletes a Job that still runs, and a migration that is stopped in the middle can leave an INVALID index), and then run `kubectl -n <namespace> delete jobs -l 'app.kubernetes.io/component in (migrate, gate-client, gate)'`.

## Toolchain update procedure

The Rust toolchain version is held in four places. `make validate-invariants` fails when the first three, which are protected configuration, differ; `make toolchain-copies` (part of `make service-checks`) fails when the fourth differs from the first:

| Place | What it holds |
| --- | --- |
| `rust-toolchain.toml` | the channel, for every local and CI build |
| `Dockerfile` | the tag (and digest) of the builder image, a literal `FROM` reference |
| `Cargo.toml` | `rust-version` in `[workspace.package]` |
| `.qlty/qlty.toml` | `rust` in `[runtimes.enabled]`, for the Qlty check of pull requests |

Dependabot opens one pull request for the toolchain file and one for the images. Do not merge them separately: each leaves the places unequal and fails the invariant gate.

1. Create one branch from `main`.
2. Take the toolchain change of the Dependabot toolchain pull request and the builder-image change (tag and digest) of the Docker pull request, and set `rust-version` and the `rust` of `.qlty/qlty.toml` to the same version. Close both Dependabot pull requests when yours is open.
3. Review `make/tool-versions.mk` for the new toolchain (see the next section), because Dependabot cannot update that file.
4. Run `make ci`. Fix new compiler or clippy findings; do not weaken a lint or add a suppression to pass.
5. Open one pull request, title `chore(#<issue>): update Rust to <version>`, and ask a maintainer to add the label `approved-config-change`. The change-control job fails without it because the files are protected.
6. Merge with squash. Releases are not triggered by a `chore` commit.

## Tool-version review

Every tool the Make targets and the scripts use has its version, or its image reference with tag and digest, in `make/tool-versions.mk`. Dependabot cannot update this file, so a maintainer reviews it with each toolchain update and at least once a quarter.

CI installs the cargo tools with `taiki-e/install-action`, pinned by commit, with `fallback: none`. A version may therefore be raised only to a version that the file `manifests/<tool>.json` of the pinned install action lists. The pinned commit lists every cargo tool at its pinned version, and `typos` up to 1.52.0.

1. Look up the newest release of the tool and read `manifests/<tool>.json` at the pinned action commit.
2. If the newer version is listed, change it in `make/tool-versions.mk` and in every `tool:` entry of the workflows. `make validate-invariants` fails when a `tool:` entry differs from the file.
3. If it is not listed, first bump the install action (a pull request that changes the pin and its tag comment), then raise the tool.
4. For an image, take the tag and the digest from the registry and keep both in the reference.
5. Run `make ci` and open a pull request with the label `approved-config-change`.

## First measurements

These tables record what the first runs cost, so that later changes can be judged against them. The local values were entered by Story 10.5; the hosted-runner values are those of the first complete pipeline run, on commit `db7fe08` of the bootstrap pull request on 2026-11-11, of the first run of the scheduled workflow on `main`, on commit `3e0bd3e` on 2026-11-11, of a dispatch of that workflow on the branch of the follow-up pull request #2, on commit `027e1f1` on 2026-11-11, of the first warm pull-request runs, on commits `e9eef29` and `95547ba9506b6e54d04747203b1a1a06ba693904` of pull request #2 on 2026-11-12, and of a second dispatch of the scheduled workflow on that branch, on commit `da5ea9c` on 2026-11-12 (run 43151995703). No documentation-only pull request has run yet: its duration (budget 5 minutes) is an estimate, below.

Conditions of the local runs, 2026-11-11: a virtual machine with 4 vCPUs, 15 GB of memory and Linux 6.18, a fresh clone in a temporary directory (project name `service-clone`), no build directory and no compiler cache. Cargo ran with `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0` and everything else at its default. The hosted jobs use the same two settings: the pull-request jobs that run cargo on the runner receive both from the toolchain action (`actions-rust-lang/setup-rust-toolchain` sets them), and the scheduled clean-clone job `clean-bootstrap-ci`, which does not use that action, sets both in the `env` of its workflow. The pinned tools were already installed on the machine, so `make bootstrap` did not compile them. Both container images were built beforehand from the same commit and the runs used `BUILD_IMAGE=0`, so the image builds are not part of any duration below. The development image had been built earlier the same day, and its inputs (`make/tool-versions.mk`, `scripts/install-tools.sh`, `scripts/install-bats.sh` and the base image) had not changed since. The machine was shared with other work (load average 3.84 at the start of `make bootstrap`). The commit is `d152806`.

Local runs, on that machine:

| Command | Date | Duration | Budget of the PRD | Budget met | Notes |
| --- | --- | --- | --- | --- | --- |
| `make bootstrap` | 2026-11-11 | 116 s (1 min 56 s) | `GET /ping` within 15 minutes | yes, without tool and image builds (see the conditions) | clean clone, no build directory; `GET /ping` answered 200 right after the command returned; it compiled no tool and built no image (see the conditions) |
| `make ci` | 2026-11-11 | 1482 s (24 min 42 s) | within 45 minutes on 4 vCPUs | yes, without the production image build (see the conditions) | after `make bootstrap`, cold build directory; exit 0, 297 Bats tests, all `ok`; stages below |
| `make start` | 2026-11-11 | 12 s | within 60 s with images and cache present | yes | after the `make ci` run, images and build output present, the stack stopped before |
| `make ci base_ref=HEAD` (Story 10.4, for comparison) | 2026-11-11 | 1575 s (26 min 15 s) | within 45 minutes on 4 vCPUs | yes | warm compiler cache and build directory in the working tree, commit `ecbca71`, 295 Bats tests; this run is not comparable with the cold run above: it used other cargo settings and ran beside other work |
| `make mutation-tests` (Story 9.3, all 8 shards, one after the other) | 2026-11-11 | 339 s to 1146 s per shard, see below | none | not applicable | 665 mutants: 409 caught, 256 unviable, none missed or timed out |
| `npx --yes @devcontainers/cli@0.90.0 build`, the two features of `.devcontainer/devcontainer.json` only (partial) | 2026-11-11 | 79 s | none | not applicable | partial evidence: `build` was replaced by a development image built earlier on this machine (plus the network settings the machine needs), so only the two feature layers were built; common-utils 2.7.1 created the user `dev` (uid and gid 1000, groups `dev` and `docker`) and docker-in-docker 4.1.3 with `moby: false` installed Docker 29.9.3, Compose v2.40.3 and buildx v0.39.0 on Debian trixie; the first full build of the committed definition, by the job `devcontainer-build` of the scheduled run on commit `3e0bd3e` (below), failed in the common-utils feature, which this run did not show because the kernel setting `fs.protected_regular` is 0 on this machine; the build of the fixed definition passed on a hosted runner (run 43119953189, below) |

The budgets are the ones of the PRD. All three are met by the local runs; no budget, threshold or timeout was changed. The local runs are not a measurement of a cold hosted runner: they excluded the installation of the tools and both image builds (see the conditions). The hosted runs of commit `db7fe08` measured the two image builds, each in a job that starts without any cache (the image caches are saved on `main` only, and `main` had not run these workflows):

| Part excluded locally | Hosted job and step | Duration |
| --- | --- | --- |
| cold build of the development image | `Bats: surface`, build step 16:29:11Z to 16:32:05Z | 2 min 54 s |
| cold build of the production image | `Smoke load tests`, build step 16:28:40Z to 16:32:40Z | 4 min 0 s |

Estimate for a cold hosted runner, from these figures and the local runs (a sum of figures from two machines with 4 vCPUs each, not a measurement): `make bootstrap` about 116 s plus 2 min 54 s, that is about 4 min 50 s, plus the installation of the pinned tools, which no run has measured (budget 15 minutes); `make ci` about 24 min 42 s plus 4 min 0 s, that is about 28 min 42 s (budget 45 minutes). The first run of the scheduled job `clean-bootstrap-ci`, which runs both commands on a clean clone on a hosted runner, measured them and confirms the budgets of both (see the scheduled run below).

Stages of the `make ci` run, from the timestamps of the log (the stage that was running was sampled every 2 s, so each boundary is accurate to about 2 s):

| Stage | Duration |
| --- | --- |
| 1 `ci-preflight` | 50 s |
| 2 `ci-static-analysis` | 3 min 53 s |
| 3 `ci-tests` | 3 min 11 s |
| 4 `ci-contracts` | 28 s |
| 5 `ci-mutation` | 2 s (empty diff, no mutants) |
| 6 `ci-delivery` | 54 s |
| 7 `ci-cli` | 15 min 24 s |
| Total | 24 min 42 s (1482 s) |

The six Bats groups run one after the other inside stage 7, files in alphabetical order. The duration of a test is the time between its result line and the one before it, so the first test of a file also carries its `setup_file`. Each file belongs to the group of its `file_tags` line.

| Group | Tests | Duration |
| --- | --- | --- |
| `surface` | 78 | 6 min 9 s |
| `repository` | 144 | 3 min 0 s |
| `load` | 24 | 2 min 22 s |
| `tests` | 16 | 1 min 53 s |
| `quality` | 24 | 1 min 5 s |
| `contracts` | 11 | 57 s |
| Total | 297 | 15 min 26 s |

The sum is two seconds above the stage because the first Bats line is counted from the start of the command.

Mutation run of Story 9.3 on commit `3650cd4`, on the same machine with its own PostgreSQL, the shards run one after the other with the mutation slot of the machine: 665 mutants in 8 shards of 84 (the last one 77), all of them tested, none missed, none timed out. The duration of a shard from its start to its exit, which includes waiting for a free slot and the unmutated baseline build of the shard itself (339 s for the first shard, falling to 11 s for the last as the build directory warmed):

| Shard | Mutants | Caught | Unviable | Duration |
| --- | --- | --- | --- | --- |
| 0/8 | 84 | 47 | 37 | 1146 s |
| 1/8 | 84 | 38 | 46 | 819 s |
| 2/8 | 84 | 30 | 54 | 556 s |
| 3/8 | 84 | 58 | 26 | 358 s |
| 4/8 | 84 | 30 | 54 | 371 s |
| 5/8 | 84 | 70 | 14 | 433 s |
| 6/8 | 84 | 70 | 14 | 339 s |
| 7/8 | 77 | 66 | 11 | 375 s |

On the bootstrap pull request the hosted workflow counts 697 mutants for commit `d152806` (every file is new against `main`, which holds only the root commit) and divides them into shards of 150, which gives 5 shards. The 665 mutants above belong to the earlier commit `3650cd4`. The durations on 2026-11-11 for commit `d152806` are in the table of the pull-request jobs below. The planning job divides the mutants into shards of 150 (at least 1 and at most 8 shards); that divisor was not changed. The mean time per mutant was not computed: the local shards waited for slots and shared the machine, so a mean from them would not be a stable figure for the divisor.

Smoke load test: the `health` profile ran inside `make ci` (stage 6) with a p99 of 14.79 ms against the budget of 500 ms that `tests/Load/config.json.dist` held at the time of the run. The budget shipped since then is 50 ms, derived from the hosted-runner measurements; a p99 of 14.79 ms is within it (see `docs/load-testing.md`).

Pull-request jobs on a hosted runner, commit `db7fe08` of the bootstrap pull request, 2026-11-11, from the start and end times of the latest check run of each name. No Rust or image cache was restored, because the caches are saved on `main` only, so these are cold figures:

| Job | Date | Duration | Notes |
| --- | --- | --- | --- |
| `format-check` | 2026-11-11 | 17 s | check `Formatting check` |
| `static-analysis` | 2026-11-11 | 2 min 11 s | check `Static analysis` |
| `tests` | 2026-11-11 | 4 min 6 s | check `Tests and coverage` |
| `e2e-tests` | 2026-11-11 | 2 min 38 s | check `End-to-end tests` |
| `mutation-shard` (longest shard) | 2026-11-11 | 11 min 46 s | shard 1/5 of commit `db7fe08`; the other four took 6 min 0 s, 7 min 18 s, 8 min 37 s and 9 min 8 s. Earlier, on commit `d152806`, shard 1/5 took 15 min 32 s and the other four 5 min 28 s, 7 min 32 s, 7 min 49 s and 9 min 0 s |
| `bats-group` (longest group) | 2026-11-11 | 10 min 19 s | group `surface`, which includes the cold build of the development image (2 min 54 s); the other groups took 9 min 0 s (`contracts`), 8 min 38 s (`load`), 7 min 2 s (`tests`), 4 min 41 s (`quality`) and 3 min 56 s (`repository`) |
| `schemathesis` | 2026-11-11 | 4 min 34 s | check `Schemathesis` |
| `smoke-load-tests` | 2026-11-11 | 5 min 21 s | check `Smoke load tests`, which includes the cold build of the production image (4 min 0 s) |
| `image-scan` | 2026-11-11 | 5 min 30 s | check `Production-image scan` |
| `docs-check` | 2026-11-11 | 1 min 41 s | check `Documentation drift` |

The whole pull request on that commit: the first check started at 16:28:08Z, the last check other than the mutation check (`Makefile tests (Bats)`) ended at 16:39:01Z, 10 min 53 s later, and the mutation check (`Mutation tests`) ended at 16:43:53Z, 15 min 45 s after the first start. This is within the cold budget of 40 minutes, the mutation check apart, and within the 45 minutes per shard of the mutation check; the Bats requirement of 20 minutes, read per group because the six groups are separate jobs, is met by the longest group with 10 min 19 s.

The warm budget of 20 minutes was measured on pull request #2, the first pull request after the push of `3e0bd3e` to `main` had saved the caches. The figures come from the check suites and check runs of each commit (GitHub API, `commits/<sha>/check-suites` and `commits/<sha>/check-runs`). The push time is the creation time of the first check suite of the commit, and the end is the end of the last of the 36 required checks of `docs/repository-settings.md`. All 36 ran on both commits. `Protected configuration` failed on both, because the pull request changes protected files and carries no `approved-config-change` label yet; that is the gate working, and its time counts like that of any other check.

| Commit | Date | Push (first check suite) | Last required check | Duration | Budget met | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `e9eef29` | 2026-11-12 | 00:29:14Z; the first check started at 00:29:21Z | `Makefile tests (Bats)`, 00:38:14Z | 9 min 0 s | yes (20 minutes) | warm: the toolchain steps restored the entries saved by the push of `3e0bd3e` with `full match: true` (for example `v0-rust-tests-...` in `Tests and coverage` and `v0-rust-mutation-...` in `Mutation shard 0/1`); 50 check runs: 47 jobs of the seven pull-request workflows, 2 code-scanning results and the skipped review bot; the mutation check `Mutation tests` was among them and ended at 00:33:37Z (4 min 23 s), so the figure is the same with and without it; the longest job was `Bats: surface` (8 min 39 s), the first recorded exception of NFR40 |
| `95547ba9506b6e54d04747203b1a1a06ba693904` | 2026-11-12 | 01:16:22Z; the first check started at 01:16:29Z | `Makefile tests (Bats)`, 01:25:43Z | 9 min 21 s | yes (20 minutes) | partly warm: this commit renamed the shared keys `mutation-in-place` and `bats-tests-in-place`, under which nothing was saved yet (`No cache found.`), so `Mutation shard 0/1` and `Bats: tests` ran cold; `Mutation tests` ended at 01:21:09Z (4 min 47 s); the longest job was again `Bats: surface` (9 min 1 s); 50 check runs, as above |

A documentation-only pull request (budget 5 minutes) runs the jobs `Changes (Quality)`, `Changes (Tests)`, `Changes (Security)`, `Change control`, `Security policy`, `Repository checks`, `Advisory audit` and `Release shape`, and the aggregator `Smoke load tests` passes at once; the change detection skips every other job. The longest is `Repository checks`, which builds the service for the documentation check.

Scheduled run on a hosted runner: run 43107219243 of the workflow `Scheduled verification`, started by hand (`workflow_dispatch`) on `main` after the merge of the bootstrap pull request, commit `3e0bd3e`, 2026-11-11, on GitHub-hosted runners with the label `ubuntu-24.04`. The job `Clean bootstrap and make ci` (`clean-bootstrap-ci`) restores no cache (its log does not show the number of CPUs of the runner); its `make bootstrap` installed the pinned tools, built the development image and started the stack. Durations from the start and end times of the steps and of the job:

| Step of `clean-bootstrap-ci` | Duration | Budget of the PRD | Budget met | Notes |
| --- | --- | --- | --- | --- |
| `Bootstrap` (`make bootstrap`) | 447 s (7 min 27 s) | `GET /ping` within 15 minutes | yes | the application container reported healthy at the end of the step; its health check sends `GET /ping` |
| `Run every gate` (`make ci`) | 1828 s (30 min 28 s) | within 45 minutes | yes | exit 0, 378 Bats tests, all `ok` |
| `Require a clean working tree` | 0 s (start and end in the same second) | none | not applicable | passed: the two commands left the working tree unchanged |
| the whole job | 2294 s (38 min 14 s) | none | not applicable | from the start to the end of the job |

This run confirms the budgets of NFR35 for `make bootstrap` (15 minutes) and `make ci` (45 minutes) on a hosted runner, from a clean clone with no restored cache and no manual step (NFR34). It did not measure the third budget, `make start` with images and build output present (60 s), which only the local run above measured (12 s). The job therefore has two more steps between `Bootstrap` and `Run every gate`: `Stop the stack` (`make stop`) and `Start the stack and time it`. The second times `make start`, writes `make start: <seconds> s (budget 60 s)` to the job summary and fails above 60 s; the failure summary names either step. Both run before `make ci`, so a dispatch on a branch measures them too, although its `make ci` stops at the configuration guard (see the dispatch below). The next dispatch on the branch measured it on a hosted runner: run 43151995703 of `Scheduled verification` (`workflow_dispatch` on commit `da5ea9c`, 2026-11-12, runner label `ubuntu-24.04`), job `Clean bootstrap and make ci` (job 130963102019): `Bootstrap` 452 s, `Stop the stack` 3 s, and `Start the stack and time it` printed `make start: 12 s (budget 60 s)`. The third budget of NFR35 is met on a hosted runner as well. The job then stopped at `validate-configuration`, as every dispatch on that branch does (see below).

The mutation shards of the same run ran `make mutation-tests` over the whole workspace in 5 shards; every shard and the job `Mutation tests` passed: 699 mutants, 459 caught, 240 unviable, none missed or timed out. The duration is that of the job:

| Shard | Mutants | Caught | Unviable | Duration |
| --- | --- | --- | --- | --- |
| 0/5 | 140 | 58 | 82 | 9 min 17 s |
| 1/5 | 140 | 92 | 48 | 15 min 36 s |
| 2/5 | 140 | 72 | 68 | 7 min 6 s |
| 3/5 | 140 | 116 | 24 | 8 min 46 s |
| 4/5 | 139 | 121 | 18 | 8 min 19 s |

The job `Development container build` (`devcontainer-build`) of the same run failed after 2 min 55 s. The `dev` stage of the `Dockerfile` built; the common-utils feature then stopped with `/home/dev/.bashrc: Permission denied`, because the `dev` stage gave the home directory the sticky bit and the runner's kernel refuses root an append to a file of another user in such a directory (`fs.protected_regular`). The `Dockerfile` now gives the home directory mode `0777` without the sticky bit, and the build of the fixed definition passed on a hosted runner (run 43119953189, below).

Dispatch on the branch of pull request #2: run 43119953189 of `Scheduled verification`, started by hand (`workflow_dispatch`) on commit `027e1f1`, 2026-11-11, runner label `ubuntu-24.04`. Durations from the start and end times of the jobs and steps:

| Job | Duration | Result | Notes |
| --- | --- | --- | --- |
| `Development container build` (job 130857597533) | 2 min 55 s (175 s), of which the build step 2 min 51 s | passed | FR95 and FR118 for the build: the devcontainers CLI 0.90.0 built the `dev` stage of the `Dockerfile` (the tool installation `[dev 5/6]` 109.5 s; `[dev 6/6]` now gives `/home/dev` mode `0777`) and both features, common-utils in 16.8 s (`useradd` warns that `/home/dev` exists; no error) and docker-in-docker in 13.6 s (`docker-in-docker-debian script has completed!`); last line `{"outcome":"success",...}` |
| `Clean bootstrap and make ci` | 8 min 23 s | failed, as expected on a branch | `Bootstrap` passed in 472 s (7 min 52 s), within the 15 minutes of NFR35; `make ci` stopped after 11 s at `validate-configuration`: the guard compares the branch with `main`, where 13 protected files differ, and a dispatch carries no pull-request label (`[FAIL] Configuration validation failed`, `Approve with the label approved-config-change`); this is the guard working, not a defect |
| `Mutation shard 0/5` to `Mutation shard 4/5`, `Mutation tests` | 7 min 26 s to 15 min 54 s per shard | passed | over the whole workspace |
| `Security gates` | 2 min 24 s | passed | |
| `Code scanning (rust)`, `Code scanning (actions)` | 9 min 30 s, 52 s | passed | |

Since that run the job `devcontainer-build` also starts the container and checks it from inside (FR118). Each check is a step of its own, with its own log under `target/`, and the failure summary names the failing step and shows the end of its log:

1. `npx --yes @devcontainers/cli@0.90.0 up --workspace-folder .` starts the container with the docker-in-docker entry point and runs its `postCreateCommand`, `make install-hooks && make doctor`; the doctor requires `docker info` to answer.
2. `npx --yes @devcontainers/cli@0.90.0 exec --workspace-folder . docker info` reaches the inner container engine.
3. `npx --yes @devcontainers/cli@0.90.0 exec --workspace-folder . make format-check` runs a toolchain target with the pinned toolchain.
4. `npx --yes @devcontainers/cli@0.90.0 exec --workspace-folder . make start-deps` starts PostgreSQL through compose on the inner engine.

The CLI version of every step equals `DEVCONTAINER_CLI_VERSION` of `make/tool-versions.mk` (G31 rule (b)). Run 43119953189 had only the build step. Run 43151995703 (dispatch on commit `da5ea9c`, 2026-11-12, runner label `ubuntu-24.04`), job `Development container build` (job 130963101979), passed every step:

| Step | Duration | Result | Last lines of its log |
| --- | --- | --- | --- |
| Build the development container | 164 s | passed | `{"outcome":"success","imageName":["vsc-rust-service-template-..."],...}` |
| Start the development container (`up`) | 7 s | passed | `Running the postCreateCommand from devcontainer.json...`; the doctor printed `[OK]` for every tool, among them `Docker Engine 29.9.3`, `Docker Compose plugin 2.40.3`, `cargo, toolchain 1.99.1` and `cocogitto 7.0.0`; `{"outcome":"success",...,"remoteUser":"dev","remoteWorkspaceFolder":"/app"}` |
| Reach the container engine inside the container (`docker info`) | under 1 s | passed | `Server Version: 29.9.3` |
| Run a toolchain target inside the container (`make format-check`) | 1 s | passed | `cargo fmt --all --check`, exit 0 |
| Start the backing services through the inner engine (`make start-deps`) | 29 s | passed | `Container app-database-1  Healthy` |

This is the hosted proof of FR118: in the container the toolchain targets work and the container engine is reachable.

## Build caches in CI

Every job that compiles Rust code or builds an image restores a cache that a run on `main` saved; pull requests restore it and also save their own, scoped by GitHub to the pull-request ref, so a later push to the same pull request starts warm and `main` is never written by a pull request (NFR40; the buildx `cache-to` follows the same rule). The workflows set `CARGO_PROFILE_DEV_DEBUG` and `CARGO_PROFILE_TEST_DEBUG` to `0`: CI needs no debuginfo, panics keep file and line, and the caches are smaller. NFR40 names four exceptions, numbered as in open item 5 of the delivery document of the planning bundle: (1) the `surface` Bats group, which compiled inside the development container (`make bats` of the nightly run); (2) the weekly `devcontainer-build` job, which builds without a layer cache on purpose; (3) the weekly job `Clean bootstrap and make ci` (`clean-bootstrap-ci`) of `scheduled.yml`, which restores no cache because FR95 and NFR34 require its `make bootstrap` and `make ci` to start from a clean checkout with no restored cache; (4) for the rerun clause, on a rerun of a pull-request commit, the third-party crates that a mutation shard still compiles because its packages need them and the saver on `main` did not build them (see [the package selection](#what-a-restored-cache-cannot-cover-the-package-selection)). Images use the BuildKit layer cache of GitHub (`type=gha`, scopes `prod-image`, `fixtures-image` and `dev-image`, written with `mode=max` on `main` and on pull requests).

### Building the production image once

`tests.yml` builds the production image (`image-scan`, Dockerfile target `prod`, which also scans it) and the Schemathesis fixtures image (`build-fixtures-image`, target `fixtures`) once per run, exports them with `outputs: type=docker,dest=...` and uploads them as the one-day artifacts `prod-image` and `fixtures-image`. The jobs `schemathesis` and `smoke-load-tests-shard` (four shards; the check `Smoke load tests` aggregates them) download them and run `docker load`, with `BUILD_IMAGE=0`; the fixtures image is named by `FIXTURES_IMAGE` (`service-under-test:fixtures`): when `BUILD_IMAGE=0` and `FIXTURES_IMAGE` is set, `scripts/service/schemathesis-seed.sh` names that image for both seed services in a temporary compose override and runs them without `--build` (compose has no `run --no-build`; without `--build` it uses the named image), otherwise it builds the image as before. The buildx caches (scopes `prod-image`, `fixtures-image`, `dev-image`) are saved on `main` and on pull requests.

### Nightly runs

`scheduled.yml` runs a part of the mutation suite and the six Bats groups on `main` every night at 22:30 UTC, and when it is started by hand (Actions, "Scheduled verification", "Run workflow"). The whole mutation scope does not fit in one run: `scripts/ci/mutation-plan.sh` splits it into parts of at most 30 mutants and takes the next 24 each night, so a round over about 7,000 mutants takes about 10 nights. `scripts/ci/nightly-plan.sh` looks up what already passed on the same commit, the Bats suite and each mutation part for itself; a night leaves that out, and a run started by hand does not. The weekly run (Monday 04:23 UTC) keeps the clean bootstrap, the security gates, code scanning, the dev container, the pooler, the image runtime, the database isolation and the restart under load.

A failed scheduled run opens one issue `Scheduled run failed: <run>` (`nightly-alert.yml`, `scripts/ci/nightly-alert.sh`); it also watches `soak.yml`, `supply-chain.yml` and `template-sync-app.yml`. A later failure adds a comment, and the next green run closes the issue. The issue of the nightly run stays open after a green night, because that night tested other mutation parts: close it by hand once the fix is proven. To handle one, open the linked run, fix the cause in a pull request and start the workflow by hand after the merge. A run by hand tests the mutation parts of the current night, which may not include the failed one, so prove the fix of a mutation part with `make mutation-tests MUTANTS_SHARD=<p>/<n>` (the part from the name of the failed job), or with `make mutation-tests-diff` when the number of mutants has changed and the part has moved. The nightly and the weekly run have separate issues.

The Bats suite was in no scheduled run between 2026-12-20 and 2026-12-26. The measurements below that name Bats jobs describe the runs before that.

### Rust caches

The toolchain action (`actions-rust-lang/setup-rust-toolchain` 2.0.1) runs `Swatinem/rust-cache` 2.9.3. It caches `target/` and the registry, git checkouts and installed binaries of the cargo home under the key `v0-rust-<cache-shared-key>-Linux-x64-<hash 1>-<hash 2>`. Hash 1 covers the compiler version and every variable whose name starts with `CARGO`, `CC`, `CFLAGS`, `CXX`, `CMAKE` or `RUST`; hash 2 covers the manifests, `Cargo.lock`, `rust-toolchain.toml` and `.cargo/config.toml`. The only restore key is the key without hash 2, matched as a prefix, so a changed lock file restores the previous entry of the same shared key. Before saving, rust-cache removes the build output of the workspace crates and keeps that of the third-party crates.

rust-cache saves nothing when the restore was an exact hit (`Cache up-to-date.`). An entry is therefore never refreshed while the lock file and the toolchain stay the same. When what a saver builds changes, rename its shared key, or the old entry stays in use. For this reason `mutation` became `mutation-in-place` and `bats-tests` became `bats-tests-in-place` when cargo-mutants started building in the checkout. The entries saved under the old names held no build of the dependencies that the in-place builds need.

| Shared key | Saver (on `main`) | Other jobs that restore it |
| --- | --- | --- |
| `check` | `static-analysis` | `code-scanning` (scheduled) |
| `service-checks` | `service-checks` | `change-control`, `repository-checks` (only its documentation step) |
| `crate-checks` | `crate-checks` | none |
| `tests` | `tests` | `integration-tests-pooler` (scheduled), `Coverage upload` (`coverage.yml`) |
| `e2e` | `e2e-tests` | none |
| `mutation-in-place` | `mutation-shard` with index 1, in `scheduled.yml` (since 2026-12-20 `tests.yml` has no mutation job) | `mutation-plan`, the other shards |
| `bats-surface`, `bats-quality`, `bats-tests-in-place`, `bats-contracts`, `bats-load`, `bats-repository` | `bats-group`, in `scheduled.yml` | none |

GitHub keeps at most 10 GB of caches for a repository and deletes the least recently used ones first. The six Bats entries are new on `main` since 2026-12-26 and count against it.

Since 2026-12-26 the short jobs are joined, so three keys replace five: `service-checks` (before: `service-debug` and `xtask`) and `crate-checks` (before: `crate-isolation` and `query-metadata`), next to `check`. `crate-checks` has a key of its own because its commands select other packages, features and targets than the workspace build that saves `check` (see [the package selection](#what-a-restored-cache-cannot-cover-the-package-selection)). Its two gates write their output to `target/crate-isolation.log` and `target/query-metadata.log` (with `set -o pipefail`, so the step keeps the status of the gate), and the step after each, which runs even when the gate failed, prints `Third-party crates compiled: <count>`: the `Compiling` and `Checking` lines without a path, after the colour codes are removed. rust-cache removes the files at the top of `target/` before it saves, so a restored entry never brings an old log back. The measurements and check lists below name the jobs and keys of the time they were made.

### Mutation testing builds in the checkout

By default cargo-mutants copies the source tree to a scratch directory in the system temporary directory, without `target/` (its option `copy_target` is off by default), and builds there. The restored cache then cannot help: the hosted rerun of an unchanged commit compiled 321 third-party crates in `Mutation shard 0/1`, and the entry it restored, saved by a run on `main` that had also built in a scratch copy, held no dependency build output.

The scheduled run therefore sets `MUTANTS_IN_PLACE: '1'` on the `mutation-shard` jobs of `scheduled.yml`; no pull-request job sets it (mutation testing left `tests.yml` on 2026-12-20). When the G15 test of `make_tests.bats` runs with `RUN_MUTATION_TESTS=1`, it passes the value on itself, because every Bats test unsets the Make variables of the caller. Exactly the value `1` adds `--in-place` to the command of `mutation-tests` and `mutation-tests-diff`, and any other value adds nothing. It is not an argument hook: no other flag can reach cargo-mutants this way, and `make_tests.bats` checks this. cargo-mutants then builds in the checkout and reuses the `target/` that the cache restored. The timeouts do not change, because cargo-mutants derives the test timeout from the baseline test time and sets no build timeout here.

Keep the switch unset locally. In place, cargo-mutants writes each mutant into the source file and writes the original text back after the mutant, also when the build tool fails. The tree is the same at the end, but it is rewritten while the run lasts, and a run killed in between leaves a mutant behind. A property test that a mutant makes fail can also leave a `proptest-regressions/` file next to its source. A scratch copy collects the same file, which every mutant of the run then reads, so the outcomes do not depend on the mode. In place, the file stays in the working tree; the hosted checkout is discarded after the job.

The same selection was run both ways on 2026-11-12 with cargo-mutants 27.1.0: 23 mutants in four files, the fixture function of the G15 test appended to `xtask/src/cli.rs`. Both runs gave 17 caught, 2 missed, 4 unviable and no timeout, with the same outcome for every mutant and status 2 for both. The G15 test of `make_tests.bats` compiled 40 third-party crates in a scratch copy (24.9 s) and none in place with a warm `target/` (16.8 s).

### What a restored cache cannot cover: the package selection

Which third-party crates cargo builds, and with which features, depends on the packages that a command selects. cargo-mutants builds its baseline with `--package` for every package that has a mutant in the shard, and then each mutant with `--package` for its own package. The saver on `main` builds only the selections of its own shard. On the current tree the full run has 701 mutants in 5 shards, and the saver's shard holds the mutants of `health-check-application`, `health-check-domain`, `health-check-infrastructure` and `service`. A pull-request shard whose mutants lie elsewhere still compiles the crates that differ.

The table below gives the third-party compile units of one pull-request shard, counted from the `Compiling` lines without a path. Each count starts from a target directory that holds exactly what the saver builds: its baseline and one build per package, 508 compile units from an empty directory. The commands are the cargo-mutants build commands replayed in a scratch copy of commit `027e1f1` on 2026-11-12.

| Packages with mutants in the shard | Baseline | Per-package builds | Total |
| --- | --- | --- | --- |
| `service` | 0 | 0 | 0 |
| `health-check-domain` | 0 | 0 | 0 |
| `shared-application` | 0 | 0 | 0 |
| `xtask` | 17 | 0 | 17 |
| `shared-domain` | 15 | 0 | 15 |
| `shared-infrastructure` | 15 | 0 | 15 |
| `some-module-application`, `some-module-domain`, `some-module-infrastructure` | 49 | 8, 7, 13 | 77 |
| `service`, `shared-domain` | 13 | 0, 9 | 22 |

Before the switch, every shard compiled every third-party crate of its selection on every run.

A warm-up on the saver does not close the gap. It was measured with every package with mutants built alone, plus the whole workspace: that costs 213 compile units on the saver and raises the build output from 2.80 GB to 4.64 GB. After it, 4 of 9 sampled baselines of two or three packages still compiled 2, 14, 31 and 38 crates, and a shard can select any of the 2047 combinations of the 11 packages with mutants. Unifying features across the workspace needs the unstable `-Zfeature-unification`; stable cargo 1.99.1 ignores `resolver.feature-unification`.

The saver's own selections also go stale. When the mutant count moves the slice boundaries, the saver's shard holds other packages, but its entry is replaced only when the lock file or the toolchain changes.

This gap is the fourth recorded exception of NFR40, for its rerun clause: 0 to 77 third-party compile units per pull-request shard, against 321 to 345 before the switch, and 0 for the selections of the saver itself. A cache saved per pull request would close it, but each entry of about 800 MB would take a share of the repository's cache quota of 10 GB for every pull request and commit, and the quota would evict the entries of `main` that every other job restores.

The same cause made two jobs of `quality.yml` recompile on every run while they restored the entry of another job:

- `Crate isolation` restored `check`. Its saver, `static-analysis`, runs two clippy passes (`cargo clippy --locked --workspace --lib --bins --all-features` and `cargo clippy --locked --workspace --all-targets --all-features`, each followed by its lint options) and `cargo doc --locked --workspace --no-deps --document-private-items`, each over the whole workspace at once, so in each of them cargo builds a third-party crate with the union of the features that all crates of the workspace ask for. `make check-crate-isolation` runs `cargo hack check --workspace --each-feature --locked`, which checks each crate alone, once per feature set of the crate; the crates of the template declare no features of their own, so the hosted log shows one `cargo check --locked` per crate (`running ... on <crate> (1/13)` to `(13/13)`). Cargo resolves features per selection, so a third-party crate is built with the features that this one crate selects, without the other crates and without the dev-dependencies, and each such feature set is a compile unit of its own that the `check` entry does not hold.
- `Persistence query metadata` restored `service-debug`. Its saver, `check-requirements`, builds only the `service` binary. `make validate-sqlx-metadata` runs `cargo sqlx prepare --workspace --check -- --all-targets --all-features --locked`, which also builds the tests and the other targets of every crate, and with them the dev-dependencies, `cucumber` among them, that the `service-debug` entry does not hold.

The third-party compile units of the gate step, counted in the hosted logs as the new count step counts them (the `Compiling` and `Checking` lines without a path, after the colour codes are removed):

| Job | Commit | Restored entry | Third-party compile units |
| --- | --- | --- | --- |
| `Crate isolation` (job 130883700953) | `e9eef29` | `v0-rust-check-...`, `full match: true` | 224 (53 `Compiling`, 171 `Checking`) |
| `Persistence query metadata` (job 130883700960) | `e9eef29` | `v0-rust-service-debug-...`, `full match: true` | 354 (55 `Compiling`, 299 `Checking`) |
| `Crate isolation` (job 131262929871) | `6a9dd24` | the same entry of `check`, `full match: false` | 224 (50 `Compiling`, 174 `Checking`) |
| `Persistence query metadata` (job 131262929917) | `6a9dd24` | the same entry of `service-debug`, `full match: false` | 354 (56 `Compiling`, 298 `Checking`) |

On `e9eef29` the restore was an exact hit, so these are the counts that a rerun of an unchanged commit gave. On `6a9dd24` only `.cargo/config.toml` had changed since the entry was saved (one `[env]` line; no manifest and not `Cargo.lock`), so hash 2 of the key was `24b880c7` against `f2938adc` of the entry and the restore matched by prefix only. The counts are the same: what the two jobs missed was their own selection, not a change of the key files. Unlike the mutation shards, each of the two jobs runs one fixed command on every run, so an entry that the job saves itself holds exactly what that command builds. Since pull request #2, each job saves a key of its own on `main` (see [the Rust caches](#rust-caches)).

### Checking the rerun clause on hosted runners

The proof comes only from hosted logs. In the logs, `<hash>` stands for the two hashes of the key.

On the first push to `main` after a key was renamed or added (for the mutation and Bats lines: the first run of `scheduled.yml` on `main`):

- `Crate isolation`: toolchain step `No cache found.`. The step after `make check-crate-isolation` prints `Third-party crates compiled: <count>`, with a high count on this cold run. The post step of the toolchain action prints `... Saving cache ...` for `v0-rust-crate-isolation-Linux-x64-<hash>` and the size of the entry.
- `Persistence query metadata`: the same lines for `v0-rust-query-metadata-Linux-x64-<hash>`, after `make validate-sqlx-metadata`.
- `Mutation shard 0/<n>` (index 1), toolchain step: `No cache found.`. The mutation step's command ends in `--shard 0/<n> --in-place`. The step after it prints `Third-party crates compiled by cargo-mutants in this shard: <count>`, with a high count on this cold run. The post step of the toolchain action prints `... Saving cache ...` for `v0-rust-mutation-in-place-Linux-x64-<hash>`. The entry is far larger than the 121,575,024 bytes of the old `mutation` entry. The artifact `mutants-1` has no `Copied source tree` line in `debug.log`, and the `Compiling` lines of `log/baseline.log` name paths in the checkout.
- `Bats: tests`: `No cache found.` for `v0-rust-bats-tests-in-place-Linux-x64-<hash>`, the TAP line `# G15: <count> third-party crates compiled by cargo-mutants (MUTANTS_IN_PLACE=1)`, and `... Saving cache ...` at the end. The G15 line needs `RUN_MUTATION_TESTS=1`, which the nightly job sets.
- A saver job that fails or is cancelled still saves, unless its restore was an exact hit. The toolchain action passes its default `cache-on-failure: true` to rust-cache, so the post step of rust-cache also runs after a failure, a cancellation or the job timeout (`post-if: success() || env.CACHE_ON_FAILURE == 'true'`). A missed mutant leaves the entry complete, because cargo-mutants tests every mutant before it exits 2. A job that was cancelled or timed out, or whose baseline failed, saves only what it built until then, and an exact hit never refreshes that entry. So check that the first saver run after a rename got to the end. Its mutation step prints the cargo-mutants summary `<count> mutants tested in <time>: ...`, which comes only after the last mutant, and `Bats: tests` prints the TAP line of G15. `Crate isolation` and `Persistence query metadata` got to the end when their gate step passed. If any of these is missing, rename the key again.

On a rerun of an unchanged pull-request commit, started after that push (for the mutation and Bats lines: on a second run of `scheduled.yml` on `main`, started by hand):

- `Crate isolation`: `Restored from cache key "v0-rust-crate-isolation-Linux-x64-<hash>" full match: true.` and `Third-party crates compiled: 0`.
- `Persistence query metadata`: `Restored from cache key "v0-rust-query-metadata-Linux-x64-<hash>" full match: true.` and `Third-party crates compiled: 0`.
- `Mutation plan` and every `Mutation shard k/n`: `Restored from cache key "v0-rust-mutation-in-place-Linux-x64-<hash>" full match: true.`. Each shard prints `Third-party crates compiled by cargo-mutants in this shard: 0` when its packages are among the saver's selections. Otherwise it prints the count of the table above for its selection, the same on the first attempt and on the rerun, because pull-request runs save nothing.
- `Bats: tests`: `Restored from cache key "v0-rust-bats-tests-in-place-Linux-x64-<hash>" full match: true.` and `# G15: 0 third-party crates compiled by cargo-mutants (MUTANTS_IN_PLACE=1)`. The G15 selection is the same on every run. The line is absent when `RUN_MUTATION_TESTS` is not `1`.

Some of this could be proven on the pull request that introduced the switch, before it was merged, because pull requests ran both suites then. Today, start `scheduled.yml` by hand on the branch instead:

- The mutation shards run in place: the command ends in `--in-place`, `debug.log` has no `Copied source tree` line, and the paths of `log/baseline.log` lie in the checkout.
- The outcome counts match the earlier run of the same diff.
- The G15 test passes in place: its TAP line shows `MUTANTS_IN_PLACE=1`, and the test checks that the planted file and `git status` are unchanged afterwards.

Recorded on pull request #2, head `95547ba9506b6e54d04747203b1a1a06ba693904` (run 43133361295 of `Tests`, 2026-11-12), before the merge:

- `Mutation shard 0/1` (job 130902830997): the mutation step's command ends in `--shard 0/1 --in-place`. It printed `Found 8 mutants to test` and `8 mutants tested in 3m: 8 caught`: the same 8 mutants of `crates/service/src/config.rs` with the same outcomes as the run of the earlier head `e9eef29` without the switch (job 130883880975, `8 mutants tested in 2m: 8 caught`; no Rust file changed between the two heads). In the artifact `mutants-1`, `debug.log` has no `Copied source tree` line, the `build_dir` of the worker is the checkout, and the `Compiling` lines of `log/baseline.log` name paths in the checkout. The count step printed `Third-party crates compiled by cargo-mutants in this shard: 321`. That is a cold count: the toolchain step found no entry under the new key (`No cache found.`).
- `Bats: tests` (job 130902681311): `No cache found.` for the new key, the TAP line `# G15: 20 third-party crates compiled by cargo-mutants (MUTANTS_IN_PLACE=1)` followed by `ok 13 G15: a function whose tests miss a mutant makes mutation-tests-diff fail with a MISSED line`, and 24 of 24 tests `ok`.

The count 0 on a rerun can be shown only after the merge. Before it, no saved entry has the new names, and pull requests do not save. Caches saved by a push to the pull request's branch are not visible to its `pull_request` runs. The rerun result is to be filled from run `<id>`: the rerun of one unchanged pull-request commit across all seven pull-request workflows, after the first push to `main` has saved the renamed keys, with the count line of every shard and the G15 TAP line of `Bats: tests`.

The keys `crate-isolation` and `query-metadata` (pull request #2) are checked the same way, after the merge of pull request #2. Before it, the runs of the pull request find nothing under the two new names (`No cache found.`) and compile the selection of both jobs from nothing, so their count lines show cold counts. Check to run:

1. The first push to `main` after the merge: in `Crate isolation` and `Persistence query metadata`, the gate step passed and the post step of the toolchain action printed `... Saving cache ...` for `v0-rust-crate-isolation-Linux-x64-<hash>` and `v0-rust-query-metadata-Linux-x64-<hash>`, each with its `Cache Size`. Result: to be measured after the merge of pull request #2.
2. The rerun of one unchanged pull-request commit after that push, the run of the previous paragraph: both jobs print `Restored from cache key ... full match: true.` and `Third-party crates compiled: 0`. Result: to be measured after the merge of pull request #2.
3. The quota: in the same rerun, every other job that restores a key still restores the entry that `main` saved. A `No cache found.` there means that the quota of 10 GB evicted an entry of `main`. Then the two keys cannot be kept within the quota, and the counts of the table in [the package selection](#what-a-restored-cache-cannot-cover-the-package-selection) are recorded as a fifth exception of NFR40 instead. Result: to be measured after the merge of pull request #2.

## Accepted findings: `.trivyignore` and `.gitleaksignore`

A finding of a scanner is fixed, not accepted, unless no fix exists. An accepted finding is an entry with a date, a reason and a review date, so that nothing stays accepted without a decision.

`.trivyignore` lists vulnerability identifiers for the image scan (`make image-scan`, severities HIGH and CRITICAL). One identifier per line, with the comment lines directly above it:

```text
# 2026-11-10: libexample 1.2.3 in the runtime layer; no fixed package exists yet.
# The vulnerable function is not reachable from the service. Review by 2027-02-10.
CVE-2026-00000
```

The publish workflow on `main` scans the image again and refuses every CRITICAL finding, with or without a fix. It reads only the file `.trivyignore.yaml` (`id`, `statement` and `expired_at`, at most 90 days ahead), which this repository does not have: an accepted CRITICAL finding needs an entry there too.

`.gitleaksignore` lists fingerprints of accepted secret-scan findings, one fingerprint per line, with a dated comment above it. Take the fingerprint from the finding that `make secrets-scan` prints (`<commit>:<file>:<rule>:<line>` for a history finding, `<file>:<rule>:<line>` for a working file):

```text
# 2026-11-10: documented example token in an example file, not a credential. Review by 2027-02-10.
config/example.txt:generic-api-key:42
```

Rules for both files:

1. Add an entry only in a pull request that states why the finding cannot be fixed. A real secret is never accepted: revoke and rotate it, then remove it from the history.
2. Every entry carries the date of acceptance, the reason and the review date. The review date is at most three months away.
3. When the review date has passed, either remove the entry (the finding is fixed) or renew it with a new date and reason.
4. Both files belong to the service after a repository is created from the template, and template sync ignores them.
