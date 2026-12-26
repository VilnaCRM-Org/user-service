use std::time::Duration;

use shared_infrastructure::persistence::sweep::sweep;
use shared_infrastructure::persistence::{
    DEFAULT_STATEMENT_CACHE_CAPACITY, MIGRATOR, PostgresSettings, UnitOfWork, connect_lazy,
    connect_lazy_as,
};
use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres, Row as _};
use tokio::time::Instant;

use crate::support;

// The tables of extensions (the views of `pg_stat_statements`, which the template database of the compose
// stack carries) are no part of what the migrations make.
const COLUMNS: &str = "SELECT table_name::text, column_name::text, data_type::text, is_nullable::text, \
    ordinal_position::text FROM information_schema.columns \
    WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations' \
    AND table_name NOT IN (SELECT relation.relname FROM pg_class AS relation \
        JOIN pg_depend AS dependency ON dependency.objid = relation.oid AND dependency.deptype = 'e' \
        WHERE relation.relnamespace = current_schema()::regnamespace) \
    ORDER BY table_name, ordinal_position";

const CONSTRAINTS: &str = "SELECT conrelid::regclass::text, conname::text, contype::text, \
    pg_get_constraintdef(oid) FROM pg_constraint \
    WHERE connamespace = current_schema()::regnamespace AND conrelid <> '_sqlx_migrations'::regclass \
    ORDER BY conname";

type Catalog = (Vec<Vec<String>>, Vec<Vec<String>>);

async fn rows(pool: &PgPool, sql: &'static str) -> Vec<Vec<String>> {
    let rows = sqlx::query(sql).fetch_all(pool).await.unwrap();
    rows.iter()
        .map(|row| {
            (0..row.len())
                .map(|index| row.get::<String, _>(index))
                .collect()
        })
        .collect()
}

async fn catalog(pool: &PgPool) -> Catalog {
    (rows(pool, COLUMNS).await, rows(pool, CONSTRAINTS).await)
}

#[sqlx::test(migrations = false)]
async fn migrations_apply_revert_and_apply_again_to_the_same_catalog(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let first = catalog(&pool).await;
    MIGRATOR.run(&pool).await.unwrap();
    let unchanged = catalog(&pool).await;
    MIGRATOR.undo(&pool, 0).await.unwrap();
    let reverted = catalog(&pool).await;
    MIGRATOR.run(&pool).await.unwrap();
    let second = catalog(&pool).await;

    assert_eq!(unchanged, first);
    assert_eq!(reverted, Catalog::default());
    assert_eq!(second, first);
}

const FAILED_MAIL_INDEX: &str = "SELECT pg_get_indexdef(index.indexrelid) FROM pg_index AS index \
    JOIN pg_class AS relation ON relation.oid = index.indexrelid \
    WHERE relation.relname = 'mail_deliveries_failed_idx' AND index.indisvalid";

const STORAGE_OPTIONS: &str = "SELECT relname::text, reloptions::text FROM pg_class \
    WHERE relnamespace = current_schema()::regnamespace AND relkind = 'r' AND reloptions IS NOT NULL \
    ORDER BY relname";

#[sqlx::test(migrations = false)]
async fn the_index_and_storage_migrations_apply_and_revert_cleanly(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let index = rows(&pool, FAILED_MAIL_INDEX).await;
    let options = rows(&pool, STORAGE_OPTIONS).await;

    MIGRATOR.undo(&pool, 20_271_220_000_100).await.unwrap();
    let index_after_revert = rows(&pool, FAILED_MAIL_INDEX).await;
    let options_after_revert = rows(&pool, STORAGE_OPTIONS).await;

    assert_eq!(index.len(), 1);
    assert!(index[0][0].contains("WHERE (status = 'failed'::text)"));
    let option_of = |table: &str| {
        options
            .iter()
            .find(|row| row[0] == table)
            .map_or_else(String::new, |row| row[1].clone())
    };
    assert!(option_of("mail_deliveries").contains("fillfactor=85"));
    assert!(option_of("auth_refresh_tokens").contains("fillfactor=85"));
    assert!(option_of("outbox_messages").contains("fillfactor=85"));
    assert!(option_of("password_reset_tokens").contains("autovacuum_vacuum_scale_factor=0.02"));
    assert_eq!(options.len(), 11);
    assert_eq!(index_after_revert, Catalog::default().0);
    assert_eq!(options_after_revert, Catalog::default().0);
}

#[tokio::test]
async fn a_lazy_pool_is_created_and_fails_a_query_within_the_acquire_timeout() {
    let settings = PostgresSettings {
        url: support::DEAD_DATABASE_URL.to_owned(),
        max_connections: 1,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_millis(500),
        statement_timeout: Duration::from_secs(5),
    };
    let started = Instant::now();

    let pool = connect_lazy(&settings).unwrap();
    let connections_after_creation = pool.size();
    let result = tokio::time::timeout(
        Duration::from_secs(10),
        sqlx::query("SELECT 1").execute(&pool),
    )
    .await
    .expect("the query must give up on its own");

    assert_eq!(connections_after_creation, 0);
    assert!(result.is_err());
    assert!(started.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn a_query_succeeds_against_the_real_database_and_connections_carry_the_statement_timeout() {
    let settings = PostgresSettings {
        statement_timeout: Duration::from_millis(1500),
        ..support::postgres_settings()
    };
    let pool = connect_lazy(&settings).unwrap();

    let one: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let timeout: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(one, 1);
    assert_eq!(timeout, "1500ms");
}

/// The statement timeout that the server shows. A one millisecond timeout can cancel even this
/// statement on a busy host, so it is asked again.
async fn shown_timeout(pool: &PgPool) -> String {
    let mut shown = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(pool)
        .await;
    for _ in 0..50 {
        if shown.is_ok() {
            break;
        }
        shown = sqlx::query_scalar("SHOW statement_timeout")
            .fetch_one(pool)
            .await;
    }
    shown.unwrap()
}

#[tokio::test]
async fn an_out_of_range_statement_timeout_is_kept_within_what_the_server_accepts() {
    let tiny = PostgresSettings {
        statement_timeout: Duration::ZERO,
        ..support::postgres_settings()
    };
    let huge = PostgresSettings {
        statement_timeout: Duration::from_hours(60 * 24),
        ..support::postgres_settings()
    };

    let mut shown = Vec::new();
    for settings in [tiny, huge] {
        let pool = connect_lazy(&settings).unwrap();
        shown.push(shown_timeout(&pool).await);
    }

    assert_eq!(shown, ["1ms", "24d"]);
}

#[tokio::test]
async fn a_statement_longer_than_the_statement_timeout_is_cancelled() {
    let settings = PostgresSettings {
        statement_timeout: Duration::from_millis(200),
        ..support::postgres_settings()
    };
    let pool = connect_lazy(&settings).unwrap();

    let result = sqlx::query("SELECT pg_sleep(3)").execute(&pool).await;

    assert!(result.is_err());
}

/// How long a connection may take to become available when the database is up.
const PATIENCE: Duration = Duration::from_secs(30);

/// Acquires a connection and tries again after every pool timeout until `PATIENCE` has passed.
///
/// The acquire timeout also covers opening a connection (TCP, authentication), so a short one can
/// expire on a loaded machine although the database is fine. The last error is returned when the
/// database does not give a connection within `PATIENCE`.
async fn acquire_patiently(pool: &PgPool) -> Result<PoolConnection<Postgres>, sqlx::Error> {
    let started = Instant::now();
    loop {
        match pool.acquire().await {
            Err(sqlx::Error::PoolTimedOut) if started.elapsed() < PATIENCE => {}
            outcome => return outcome,
        }
    }
}

#[tokio::test]
async fn the_pool_never_holds_more_connections_than_max_connections() {
    let acquire_timeout = Duration::from_millis(300);
    let settings = PostgresSettings {
        max_connections: 1,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout,
        ..support::postgres_settings()
    };
    let pool = connect_lazy(&settings).unwrap();

    let held = acquire_patiently(&pool)
        .await
        .expect("the database must give the first connection within 30 s");
    let started = Instant::now();
    let second = pool.acquire().await;
    let waited = started.elapsed();
    drop(held);
    let third = acquire_patiently(&pool).await;

    assert!(matches!(second, Err(sqlx::Error::PoolTimedOut)));
    assert!(waited >= acquire_timeout, "{waited:?}");
    assert!(third.is_ok());
}

#[tokio::test]
async fn a_unit_of_work_makes_its_changes_visible_only_after_the_commit() {
    let pool = connect_lazy(&support::postgres_settings()).unwrap();
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    sqlx::query("CREATE TEMP TABLE IF NOT EXISTS uow_probe (id int)")
        .execute(work.connection())
        .await
        .unwrap();
    let inside: i64 = sqlx::query_scalar("SELECT count(*) FROM uow_probe")
        .fetch_one(work.connection())
        .await
        .unwrap();

    work.commit().await.unwrap();

    assert_eq!(inside, 0);
}

#[sqlx::test(migrations = false)]
async fn a_rolled_back_unit_of_work_leaves_nothing_behind(pool: PgPool) {
    sqlx::query("CREATE TABLE uow_rows (id int)")
        .execute(&pool)
        .await
        .unwrap();
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    sqlx::query("INSERT INTO uow_rows VALUES (1)")
        .execute(work.connection())
        .await
        .unwrap();
    work.rollback().await.unwrap();
    let mut committed = UnitOfWork::begin(&pool).await.unwrap();
    sqlx::query("INSERT INTO uow_rows VALUES (2)")
        .execute(committed.connection())
        .await
        .unwrap();
    committed.commit().await.unwrap();

    let ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM uow_rows ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();

    assert_eq!(ids, [2]);
}

fn cached_pool(max_connections: u32) -> PgPool {
    connect_lazy(&PostgresSettings {
        max_connections,
        statement_cache_capacity: 100,
        ..support::postgres_settings()
    })
    .unwrap()
}

/// Runs the statement of the cache in its own transaction and answers the server process that ran it.
async fn in_a_transaction(pool: &PgPool, round: i32) -> (i32, i32) {
    let mut work = UnitOfWork::begin(pool).await.unwrap();
    let echoed: i32 = sqlx::query_scalar("SELECT $1::int")
        .bind(round)
        .fetch_one(work.connection())
        .await
        .unwrap();
    let process: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(work.connection())
        .await
        .unwrap();
    // The transaction stays open long enough for the others of its wave to be open at the same time.
    sqlx::query("SELECT pg_sleep(0.05)")
        .execute(work.connection())
        .await
        .unwrap();
    work.commit().await.unwrap();
    (echoed, process)
}

#[tokio::test]
async fn one_named_statement_is_used_in_many_transactions_and_on_several_server_connections() {
    let pool = cached_pool(4);
    let mut processes = std::collections::BTreeSet::new();

    for _wave in 0..5_i32 {
        let mut wave = tokio::task::JoinSet::new();
        for round in 0..4_i32 {
            let pool = pool.clone();
            wave.spawn(async move { (round, in_a_transaction(&pool, round).await) });
        }
        while let Some(done) = wave.join_next().await {
            let (round, (echoed, process)) = done.unwrap();
            assert_eq!(echoed, round);
            processes.insert(process);
        }
    }

    // Four connections hold their transactions at the same time, so behind the pooler more than one
    // server connection ran the statement that the clients prepared once.
    if support::behind_the_pooler() {
        assert!(processes.len() > 1, "{processes:?}");
    }
}

#[tokio::test]
async fn a_cached_statement_still_works_after_the_server_connection_was_lost() {
    let pool = cached_pool(1);
    in_a_transaction(&pool, 1).await;
    // Only the backend of this very transaction is ended: behind the pooler a server connection that
    // was used before may serve another test by now.
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    let answer = sqlx::query("SELECT pg_terminate_backend(pg_backend_pid())")
        .execute(work.connection())
        .await;
    assert!(answer.is_err(), "the backend must be ended: {answer:?}");
    drop(work);

    let (echoed, _process) = in_a_transaction(&pool, 2).await;

    assert_eq!(echoed, 2);
}

/// Over a direct connection only: the configuration refuses a capacity of 0 behind the pooler, where
/// the unnamed statement can be missing on the next server connection (26000).
#[tokio::test]
async fn a_direct_pool_without_a_statement_cache_still_works() {
    let pool = connect_lazy(&PostgresSettings {
        statement_cache_capacity: 0,
        ..support::direct_postgres_settings()
    })
    .unwrap();

    for round in 0..5_i32 {
        let echoed: i32 = sqlx::query_scalar("SELECT $1::int")
            .bind(round)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(echoed, round);
    }
}

/// Statements that differ in their number of parameters, the shape that a pooler which does not
/// track a statement answers with 08P01 ("bind message supplies N parameters, but prepared
/// statement requires M"), each with its parameter count.
const BURST_STATEMENTS: [(&str, usize); 4] = [
    ("SELECT $1::int", 1),
    ("SELECT $1::int + $2::int", 2),
    ("SELECT $1::int + $2::int + $3::int", 3),
    ("SELECT $1::int + $2::int + $3::int + $4::int", 4),
];

/// Clients of the burst and statements each of them runs.
const BURST_CLIENTS: usize = 32;
const BURST_ITERATIONS: usize = 20;

/// Runs one statement of the burst with `parameters` parameters of value 1, once on the pool and
/// once inside a transaction, and names what went wrong.
async fn burst_round(
    pool: &PgPool,
    statement: &'static str,
    parameters: usize,
) -> Result<(), String> {
    let mut pooled = sqlx::query_scalar::<_, i32>(statement);
    let mut in_work = sqlx::query_scalar::<_, i32>(statement);
    for _parameter in 0..parameters {
        pooled = pooled.bind(1_i32);
        in_work = in_work.bind(1_i32);
    }
    let expected = i32::try_from(parameters).unwrap();
    let direct = pooled
        .fetch_one(pool)
        .await
        .map_err(|error| error.to_string())?;
    let mut work = UnitOfWork::begin(pool)
        .await
        .map_err(|error| error.to_string())?;
    let inside = in_work
        .fetch_one(work.connection())
        .await
        .map_err(|error| error.to_string())?;
    work.commit().await.map_err(|error| error.to_string())?;
    if (direct, inside) == (expected, expected) {
        return Ok(());
    }
    Err(format!(
        "{parameters} parameters answered {direct} and {inside}"
    ))
}

/// One client of the burst: its rounds start at its own statement, so that every statement meets
/// every other one on the shared server connections.
async fn burst_client(pool: PgPool, client: usize) -> Vec<String> {
    let mut errors = Vec::new();
    let rounds = BURST_STATEMENTS
        .iter()
        .cycle()
        .skip(client)
        .take(BURST_ITERATIONS);
    for (statement, parameters) in rounds {
        if let Err(error) = burst_round(&pool, statement, *parameters).await {
            errors.push(error);
        }
    }
    errors
}

/// A burst of clients that run parameterised statements of different parameter counts through the
/// pool that production builds, with its default statement cache. With `make
/// integration-tests-pooler` the server connections are shared by every client between two
/// transactions: a statement cache of 0 (unnamed statements, which `PgBouncer` does not track) makes
/// this fail with 08P01 or 26000, the cache of the default does not.
#[tokio::test]
async fn a_burst_of_clients_with_differing_parameter_counts_meets_no_prepared_statement_error() {
    let pool = connect_lazy(&PostgresSettings {
        max_connections: u32::try_from(BURST_CLIENTS).unwrap(),
        statement_cache_capacity: DEFAULT_STATEMENT_CACHE_CAPACITY,
        ..support::postgres_settings()
    })
    .unwrap();
    let start = std::sync::Arc::new(tokio::sync::Barrier::new(BURST_CLIENTS));
    let mut clients = tokio::task::JoinSet::new();
    for client in 0..BURST_CLIENTS {
        let pool = pool.clone();
        let start = std::sync::Arc::clone(&start);
        clients.spawn(async move {
            start.wait().await;
            burst_client(pool, client).await
        });
    }

    let mut errors = Vec::new();
    while let Some(done) = clients.join_next().await {
        errors.extend(done.unwrap());
    }

    assert!(
        errors.is_empty(),
        "{} errors, first: {:?}",
        errors.len(),
        errors.first()
    );
}

const SWEEP_STATEMENT: &str = "WITH ran AS (INSERT INTO sweep_runs DEFAULT VALUES) \
    DELETE FROM sweep_rows WHERE id IN \
    (SELECT id FROM sweep_rows WHERE seen_at < $1 ORDER BY id LIMIT $2)";

/// Tables with `old` rows older than the cut-off, `young` rows newer than it and a table that
/// counts the runs of the statement.
async fn swept_tables(pool: &PgPool, old: i32, young: i32) {
    sqlx::query("CREATE TABLE sweep_rows (id int PRIMARY KEY, seen_at timestamptz NOT NULL)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE sweep_runs (id serial PRIMARY KEY)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sweep_rows SELECT n, CASE WHEN n <= $1 THEN '2000-01-01'::timestamptz \
         ELSE '2100-01-01'::timestamptz END FROM generate_series(1, $1 + $2) AS n",
    )
    .bind(old)
    .bind(young)
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, table: &'static str) -> i64 {
    let sql = if table == "sweep_runs" {
        "SELECT count(*) FROM sweep_runs"
    } else {
        "SELECT count(*) FROM sweep_rows"
    };
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

fn cutoff() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH
        .checked_add(time::Duration::days(365 * 80))
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_sweep_deletes_every_old_row_in_batches_and_stops_after_the_short_one(pool: PgPool) {
    swept_tables(&pool, 5, 3).await;

    let deleted = sweep(&pool, SWEEP_STATEMENT, cutoff(), 2).await.unwrap();

    assert_eq!(deleted, 5);
    assert_eq!(count(&pool, "sweep_rows").await, 3);
    // Two full batches and a short one: no run is spent on finding out that nothing is left.
    assert_eq!(count(&pool, "sweep_runs").await, 3);
}

#[sqlx::test(migrations = false)]
async fn a_sweep_whose_last_batch_is_full_asks_once_more_and_stops_at_nothing(pool: PgPool) {
    swept_tables(&pool, 4, 0).await;

    let deleted = sweep(&pool, SWEEP_STATEMENT, cutoff(), 2).await.unwrap();

    assert_eq!(deleted, 4);
    assert_eq!(count(&pool, "sweep_runs").await, 3);
}

#[sqlx::test(migrations = false)]
async fn a_sweep_of_nothing_runs_once_and_a_batch_of_zero_ends_after_one_run(pool: PgPool) {
    swept_tables(&pool, 3, 0).await;

    // A sweep that did not end would hang the run, so it is given a bound to fail within.
    let none = tokio::time::timeout(
        Duration::from_secs(10),
        sweep(&pool, SWEEP_STATEMENT, cutoff(), 0),
    )
    .await
    .expect("a batch of zero must end the sweep after one run");
    let runs_of_zero = count(&pool, "sweep_runs").await;

    assert_eq!(none.unwrap(), 0);
    assert_eq!(runs_of_zero, 1);
    assert_eq!(count(&pool, "sweep_rows").await, 3);
}

#[sqlx::test(migrations = false)]
async fn a_failing_statement_is_the_error_of_the_sweep(pool: PgPool) {
    assert!(
        sweep(
            &pool,
            "DELETE FROM no_such_table WHERE $1 < $2",
            cutoff(),
            2
        )
        .await
        .is_err()
    );
}

#[sqlx::test(migrations = false)]
async fn a_rollback_that_the_database_cannot_do_is_an_error(pool: PgPool) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(work.connection())
        .await
        .unwrap();
    sqlx::query("SELECT pg_terminate_backend($1)")
        .bind(backend)
        .execute(&pool)
        .await
        .unwrap();
    for _ in 0..500 {
        let alive: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE pid = $1")
            .bind(backend)
            .fetch_one(&pool)
            .await
            .unwrap();
        if alive == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert!(work.rollback().await.is_err());
}

async fn setting(pool: &PgPool, name: &'static str) -> String {
    sqlx::query_scalar("SELECT current_setting($1)")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// With `make integration-tests-pooler` this is the startup through the real `PgBouncer`: it refuses
/// a startup option that `track_extra_parameters` does not list.
#[tokio::test]
async fn the_startup_options_and_the_application_name_reach_the_server() {
    let pool = connect_lazy_as(&support::postgres_settings(), "outbox-relay").unwrap();

    assert_eq!(setting(&pool, "statement_timeout").await, "5s");
    assert_eq!(setting(&pool, "lock_timeout").await, "5s");
    assert_eq!(
        setting(&pool, "idle_in_transaction_session_timeout").await,
        "30s"
    );
    assert_eq!(
        setting(&pool, "application_name").await,
        "user-service-outbox-relay"
    );
}
