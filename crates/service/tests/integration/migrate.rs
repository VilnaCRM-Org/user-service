//! `service migrate` and `service migrate revert` against a database of its own.

use std::fs::File;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use shared_infrastructure::persistence::migrator::MIGRATOR;
use sqlx::migrate::Migrate as _;
use sqlx::{Connection as _, PgConnection, PgPool, Postgres, Transaction};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::support::{
    DEAD_DATABASE_URL, Scratch, direct_database_url, from_environment, silent_listener, stderr,
    stdout,
};

/// What a process start and the output handling may add to a wait that is bounded by its timeout.
const MARGIN: Duration = Duration::from_millis(700);

async fn migration_table_exists(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The number of migrations that the binary embeds.
fn embedded() -> usize {
    MIGRATOR
        .migrations
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .count()
}

#[sqlx::test(migrations = false)]
async fn migrate_applies_every_migration_once_and_nothing_the_second_time(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();

    let first = scratch.run(&["migrate"], &[("APP_ENV", "test"), ("DATABASE_URL", &url)]);
    let second = scratch.run(&["migrate"], &[("APP_ENV", "test"), ("DATABASE_URL", &url)]);

    assert!(first.status.success());
    assert_eq!(
        stdout(&first),
        format!("applied {} migration(s)\n", embedded())
    );
    assert_eq!(stderr(&first), "");
    assert!(second.status.success());
    assert_eq!(stdout(&second), "applied 0 migration(s)\n");
    assert_eq!(stderr(&second), "");
    assert!(migration_table_exists(&pool).await);
}

/// The applied versions with their checksums, in their order.
async fn applied_versions(pool: &PgPool) -> Vec<(i64, Vec<u8>)> {
    sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap()
}

/// Records `version` as applied by a release that this binary does not know.
async fn record_unknown(pool: &PgPool, version: i64) {
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES ($1, 'unknown', TRUE, '\\x00', 0)",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
}

/// The version `distance` after the newest migration that the binary embeds.
fn beside_newest(distance: i64) -> i64 {
    let newest = MIGRATOR.iter().map(|m| m.version).max().unwrap();
    newest.checked_add(distance).unwrap()
}

#[sqlx::test(migrations = false)]
async fn migrate_leaves_the_migrations_of_a_newer_release_as_they_are(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "test"), ("DATABASE_URL", url.as_str())];
    assert!(scratch.run(&["migrate"], &variables).status.success());
    let (next, last) = (beside_newest(1), beside_newest(2));
    record_unknown(&pool, next).await;
    record_unknown(&pool, last).await;
    let before = applied_versions(&pool).await;

    let output = scratch.run(&["migrate"], &variables);

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "applied 0 migration(s)\n");
    assert_eq!(
        stderr(&output),
        format!(
            "the database is ahead of this release, newer migrations stay applied: {next}, {last}\n"
        )
    );
    assert_eq!(applied_versions(&pool).await, before);
}

#[sqlx::test(migrations = false)]
async fn migrate_refuses_an_unknown_migration_below_its_newest(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "test"), ("DATABASE_URL", url.as_str())];
    assert!(scratch.run(&["migrate"], &variables).status.success());
    let unknown = 1;
    assert!(!MIGRATOR.version_exists(unknown));
    record_unknown(&pool, unknown).await;
    record_unknown(&pool, beside_newest(1)).await;
    let before = applied_versions(&pool).await;

    let output = scratch.run(&["migrate"], &variables);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!(
            "error: migration {unknown} was previously applied but is missing in the resolved migrations\n"
        )
    );
    assert_eq!(applied_versions(&pool).await, before);
}

#[sqlx::test(migrations = false)]
async fn migrate_refuses_a_changed_checksum_also_when_the_database_is_ahead(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "test"), ("DATABASE_URL", url.as_str())];
    assert!(scratch.run(&["migrate"], &variables).status.success());
    let changed = beside_newest(0);
    sqlx::query("UPDATE _sqlx_migrations SET checksum = '\\x00' WHERE version = $1")
        .bind(changed)
        .execute(&pool)
        .await
        .unwrap();
    record_unknown(&pool, beside_newest(1)).await;

    let output = scratch.run(&["migrate"], &variables);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("error: migration {changed} was previously applied but has been modified\n")
    );
}

#[sqlx::test(migrations = false)]
async fn revert_refuses_a_migration_that_it_does_not_know_and_changes_nothing(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "test"), ("DATABASE_URL", url.as_str())];
    assert!(scratch.run(&["migrate"], &variables).status.success());
    let unknown = beside_newest(1);
    record_unknown(&pool, unknown).await;
    let before = applied_versions(&pool).await;

    let output = scratch.run(&["migrate", "revert"], &variables);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains(&unknown.to_string()));
    assert_eq!(applied_versions(&pool).await, before);
}

#[sqlx::test(migrations = false)]
async fn revert_walks_back_every_applied_migration_and_then_has_nothing_to_revert(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "test"), ("DATABASE_URL", url.as_str())];
    assert!(scratch.run(&["migrate"], &variables).status.success());

    for _ in 0..embedded() {
        let output = scratch.run(&["migrate", "revert"], &variables);
        assert!(output.status.success());
        assert!(stdout(&output).starts_with("reverted "));
        assert_eq!(stderr(&output), "");
    }
    let output = scratch.run(&["migrate", "revert"], &variables);

    assert!(output.status.success());
    assert_eq!(stdout(&output), "nothing to revert\n");
    assert_eq!(stderr(&output), "");
}

#[sqlx::test(migrations = false)]
async fn revert_on_a_database_that_was_never_migrated_has_nothing_to_revert(pool: PgPool) {
    let url = direct_database_url(&pool).await;

    let output = Scratch::new().run(
        &["migrate", "revert"],
        &[("APP_ENV", "test"), ("DATABASE_URL", &url)],
    );

    assert!(output.status.success());
    assert_eq!(stdout(&output), "nothing to revert\n");
}

#[test]
fn an_unreachable_database_is_retried_once_per_second_and_then_fails() {
    let scratch = Scratch::new();
    let started = Instant::now();

    let output = scratch.run(
        &["migrate"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", DEAD_DATABASE_URL),
            ("DATABASE_WAIT_TIMEOUT", "2s"),
        ],
    );

    let elapsed = started.elapsed();
    let log = stderr(&output);
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert_eq!(lines.len(), 3, "{log}");
    assert!(
        lines[0].starts_with("waiting for database (attempt 1): "),
        "{log}"
    );
    assert!(
        lines[1].starts_with("waiting for database (attempt 2): "),
        "{log}"
    );
    assert!(lines[2].starts_with("error: "), "{log}");
    assert!(
        !log.contains("unused"),
        "the password is not printed: {log}"
    );
    assert!(elapsed >= Duration::from_secs(1), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(2) + MARGIN, "{elapsed:?}");
}

#[test]
fn a_wait_shorter_than_a_second_still_makes_one_attempt() {
    let output = Scratch::new().run(
        &["migrate", "revert"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", DEAD_DATABASE_URL),
            ("DATABASE_WAIT_TIMEOUT", "100ms"),
        ],
    );

    let log = stderr(&output);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(
        log.starts_with("waiting for database (attempt 1): "),
        "{log}"
    );
}

#[test]
fn a_database_that_accepts_but_never_answers_is_a_failed_attempt_after_the_acquire_timeout() {
    let (log, status, _elapsed) = migrate_against_a_silent_database("1s", "300ms");

    assert_eq!(status, Some(1));
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(
        log.starts_with("waiting for database (attempt 1): "),
        "{log}"
    );
    assert!(
        log.contains("the connection attempt timed out\nerror: "),
        "{log}"
    );
}

/// Runs `service migrate` against a listener that never answers, and returns the log, the status
/// and the time the whole command took.
fn migrate_against_a_silent_database(wait: &str, acquire: &str) -> (String, Option<i32>, Duration) {
    let listener = silent_listener();
    let url = format!(
        "postgres://app:unused@127.0.0.1:{}/app",
        listener.local_addr().unwrap().port()
    );
    let started = Instant::now();

    let output = Scratch::new().run(
        &["migrate"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", &url),
            ("DATABASE_WAIT_TIMEOUT", wait),
            ("DATABASE_ACQUIRE_TIMEOUT", acquire),
        ],
    );

    (stderr(&output), output.status.code(), started.elapsed())
}

#[test]
fn an_attempt_is_cut_at_the_time_left_of_the_wait() {
    // An attempt that is not cut would last the whole acquire timeout of 10 s, far past the bound.
    let (log, status, elapsed) = migrate_against_a_silent_database("1500ms", "10s");

    assert_eq!(status, Some(1));
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(
        log.starts_with("waiting for database (attempt 1): "),
        "{log}"
    );
    assert!(elapsed >= Duration::from_millis(1500), "{elapsed:?}");
    assert!(
        elapsed < Duration::from_millis(1500) + MARGIN,
        "the attempt ran past the timeout: {elapsed:?}"
    );
}

#[test]
fn the_whole_wait_ends_within_the_timeout_and_no_attempt_starts_after_it() {
    let (log, status, elapsed) = migrate_against_a_silent_database("2500ms", "2s");

    assert_eq!(status, Some(1));
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(log.contains("timed out\nerror: "), "{log}");
    assert!(elapsed >= Duration::from_millis(2500), "{elapsed:?}");
    assert!(
        elapsed < Duration::from_millis(2500) + MARGIN,
        "the wait ran past the timeout: {elapsed:?}"
    );
}

#[test]
fn a_silent_database_is_attempted_again_while_time_is_left() {
    let (log, status, elapsed) = migrate_against_a_silent_database("3s", "1s");

    assert_eq!(status, Some(1));
    assert_eq!(log.lines().count(), 3, "{log}");
    assert!(log.contains("(attempt 2): "), "{log}");
    assert!(log.contains("timed out\nerror: "), "{log}");
    assert!(
        elapsed < Duration::from_secs(3) + MARGIN,
        "the wait ran past the timeout: {elapsed:?}"
    );
}

#[test]
fn a_missing_database_url_is_named_and_rejected() {
    let output = Scratch::new().run(&["migrate"], &[]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "DATABASE_URL: is required\n");
}

#[test]
fn an_invalid_wait_timeout_is_named_and_rejected() {
    let output = Scratch::new().run(
        &["migrate", "revert"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", DEAD_DATABASE_URL),
            ("DATABASE_WAIT_TIMEOUT", "soon"),
        ],
    );

    assert_eq!(output.status.code(), Some(2));
    let log = stderr(&output);
    assert!(log.starts_with("DATABASE_WAIT_TIMEOUT: "), "{log}");
    assert!(!log.contains("soon"), "the value is not echoed: {log}");
}

#[test]
fn a_report_that_cannot_be_written_fails_with_status_1() {
    let scratch = Scratch::new();
    let mut command = scratch.service(&["migrate"], &[]);
    command.stderr(Stdio::from(
        File::options().write(true).open("/dev/full").unwrap(),
    ));

    let status = command.status().unwrap();

    assert_eq!(status.code(), Some(1));
}

#[test]
fn production_refuses_an_unencrypted_migration_connection() {
    let output = Scratch::new().run(
        &["migrate"],
        &[("DATABASE_URL", "postgres://app:unused@127.0.0.1:5432/app")],
    );

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).starts_with("DATABASE_URL: must set sslmode="));
}

/// The migration that creates `oauth2_refresh_tokens_client_idx` concurrently, and the one before it.
const BEFORE_CONCURRENT_INDEX: i64 = 20_271_201_000_100;
/// The migration before the one that adds columns to the same table in a transaction.
const BEFORE_OWNER_COLUMN: i64 = 20_271_101_000_000;
const INDEX: &str = "public.oauth2_refresh_tokens_client_idx";

/// A transaction that wrote the table of [`INDEX`] and stays open: a concurrent build waits for it.
async fn open_writer(pool: &PgPool) -> Transaction<'static, Postgres> {
    let mut writer = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE oauth2_refresh_tokens IN ROW EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();
    writer
}

async fn index_is_valid(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT indisvalid FROM pg_index WHERE indexrelid = $1::regclass")
        .bind(INDEX)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn an_index_that_a_timeout_left_invalid_fails_every_later_run_until_it_is_repaired(
    pool: PgPool,
) {
    MIGRATOR
        .run_to(BEFORE_CONCURRENT_INDEX, &pool)
        .await
        .unwrap();
    let url = direct_database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [
        ("APP_ENV", "test"),
        ("DATABASE_URL", url.as_str()),
        ("DATABASE_STATEMENT_TIMEOUT", "1s"),
    ];
    let writer = open_writer(&pool).await;
    let timed_out = scratch.run(&["migrate"], &variables);
    writer.rollback().await.unwrap();
    assert_eq!(timed_out.status.code(), Some(1));
    assert!(stderr(&timed_out).contains("statement timeout"));

    // The retry skips the index by its name and records the migration; the next run has nothing
    // pending. Both must say that the index is broken.
    for _ in 0..2 {
        let retry = scratch.run(&["migrate"], &variables);
        assert_eq!(retry.status.code(), Some(3), "{}", stdout(&retry));
        assert_eq!(
            stderr(&retry),
            format!(
                "error: invalid index {INDEX}, PostgreSQL does not use it: repair it over the \
                 migration connection with `REINDEX INDEX CONCURRENTLY {INDEX};`\n"
            )
        );
    }
    assert!(!index_is_valid(&pool).await);

    sqlx::query("REINDEX INDEX CONCURRENTLY public.oauth2_refresh_tokens_client_idx")
        .execute(&pool)
        .await
        .unwrap();
    let repaired = scratch.run(&["migrate"], &variables);

    assert!(repaired.status.success(), "{}", stderr(&repaired));
    assert_eq!(stdout(&repaired), "applied 0 migration(s)\n");
    assert!(index_is_valid(&pool).await);
}

#[sqlx::test(migrations = false)]
async fn an_index_that_another_session_is_still_building_is_reported_as_in_progress(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;
    let builder = pool.clone();
    let build = tokio::spawn(async move {
        sqlx::query("CREATE INDEX CONCURRENTLY probe_idx ON oauth2_refresh_tokens (client)")
            .execute(&builder)
            .await
    });
    while !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM pg_stat_progress_create_index \
         WHERE datname = current_database() AND relid <> 0)",
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let output = Scratch::new().run(&["migrate"], &[("APP_ENV", "test"), ("DATABASE_URL", &url)]);
    writer.rollback().await.unwrap();
    build.await.unwrap().unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "index public.probe_idx is still being built by another session: run migrate again once it \
         has finished\n"
    );
}

/// Waits until PostgreSQL reports a concurrent build in the database of `pool` and shows its index,
/// which other sessions see a little later than the report. A build that shows neither within a
/// minute fails the test.
async fn until_building(pool: &PgPool) {
    let building = async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_progress_create_index \
             WHERE datname = current_database() AND relid <> 0) \
             AND EXISTS (SELECT 1 FROM pg_index WHERE NOT indisvalid)",
        )
        .fetch_one(pool)
        .await
        .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), building)
        .await
        .expect("a concurrent build and its index within a minute");
}

/// Runs `statement`, a concurrent build, on a connection of `pool` while the caller goes on.
fn start_build(pool: &PgPool, statement: &'static str) -> JoinHandle<()> {
    let pool = pool.clone();
    tokio::spawn(async move {
        sqlx::query(statement).execute(&pool).await.unwrap();
    })
}

fn migrate(url: &str) -> Output {
    Scratch::new().run(&["migrate"], &[("APP_ENV", "test"), ("DATABASE_URL", url)])
}

#[sqlx::test(migrations = false)]
async fn a_migration_in_a_transaction_gives_up_after_the_lock_timeout(pool: PgPool) {
    MIGRATOR.run_to(BEFORE_OWNER_COLUMN, &pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;

    let output = Scratch::new().run(
        &["migrate"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", &url),
            ("DATABASE_LOCK_TIMEOUT", "500ms"),
        ],
    );
    writer.rollback().await.unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("lock timeout"),
        "{}",
        stderr(&output)
    );
}

#[sqlx::test(migrations = false)]
async fn a_migration_outside_a_transaction_waits_longer_than_the_lock_timeout(pool: PgPool) {
    MIGRATOR
        .run_to(BEFORE_CONCURRENT_INDEX, &pool)
        .await
        .unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;

    let run = tokio::task::spawn_blocking(move || {
        Scratch::new().run(
            &["migrate"],
            &[
                ("APP_ENV", "test"),
                ("DATABASE_URL", &url),
                ("DATABASE_LOCK_TIMEOUT", "500ms"),
            ],
        )
    });
    until_building(&pool).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    writer.rollback().await.unwrap();
    let output = run.await.unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(index_is_valid(&pool).await);
}

/// During a rebuild the invalid index is the new copy, which the progress view does not name.
#[sqlx::test(migrations = false)]
async fn an_index_that_is_being_rebuilt_is_reported_as_in_progress(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;
    let build = start_build(
        &pool,
        "REINDEX INDEX CONCURRENTLY public.oauth2_refresh_tokens_client_idx",
    );
    until_building(&pool).await;

    let output = migrate(&url);
    writer.rollback().await.unwrap();
    build.await.unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        format!(
            "index {INDEX}_ccnew is still being built by another session: run migrate again once \
             it has finished\n"
        )
    );
}

#[sqlx::test(migrations = false)]
async fn the_copy_that_a_failed_rebuild_leaves_is_to_be_dropped(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;
    let mut rebuild = pool.acquire().await.unwrap();
    sqlx::query("SET statement_timeout = '1s'")
        .execute(&mut *rebuild)
        .await
        .unwrap();
    sqlx::query("REINDEX INDEX CONCURRENTLY public.oauth2_refresh_tokens_client_idx")
        .execute(&mut *rebuild)
        .await
        .unwrap_err();
    writer.rollback().await.unwrap();

    let output = migrate(&url);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        format!(
            "error: invalid index {INDEX}_ccnew, PostgreSQL does not use it: repair it over the \
             migration connection with `DROP INDEX CONCURRENTLY {INDEX}_ccnew;`\n"
        )
    );
}

/// Leaves `probe_idx` of `schema` invalid: a concurrent build of a unique index on duplicate rows.
async fn leave_invalid_index(pool: &PgPool, schema: &str) {
    for statement in [
        format!("CREATE SCHEMA IF NOT EXISTS {schema}"),
        format!("CREATE TABLE {schema}.probe (a INT)"),
        format!("INSERT INTO {schema}.probe VALUES (1), (1)"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE UNIQUE INDEX CONCURRENTLY probe_idx ON {schema}.probe (a)"
    )))
    .execute(pool)
    .await
    .unwrap_err();
}

#[sqlx::test(migrations = false)]
async fn an_invalid_index_of_another_schema_is_not_this_service_s(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    leave_invalid_index(&pool, "elsewhere").await;

    let output = migrate(&url);

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
}

/// The URL of a login that may migrate the database of `pool` and may not see what the sessions of
/// the test login are doing: the application login of the compose stack.
async fn unprivileged_migrator(pool: &PgPool) -> String {
    let [role, password] = ["DB_USER", "DB_PASSWORD"]
        .map(|name| from_environment(name).unwrap().into_string().unwrap());
    for statement in [
        format!("GRANT USAGE, CREATE ON SCHEMA public TO {role}"),
        format!("GRANT SELECT ON _sqlx_migrations TO {role}"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(pool)
            .await
            .unwrap();
    }
    let url = direct_database_url(pool).await;
    let (scheme, rest) = url.split_once("://").unwrap();
    let (_, host) = rest.rsplit_once('@').unwrap();
    format!("{scheme}://{role}:{password}@{host}")
}

#[sqlx::test(migrations = false)]
async fn a_build_that_the_role_cannot_see_counts_as_in_progress(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = unprivileged_migrator(&pool).await;
    let writer = open_writer(&pool).await;
    let build = start_build(
        &pool,
        "CREATE INDEX CONCURRENTLY probe_idx ON oauth2_refresh_tokens (client)",
    );
    until_building(&pool).await;

    let output = migrate(&url);
    writer.rollback().await.unwrap();
    build.await.unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("public.probe_idx is still being built"),
        "{}",
        stderr(&output)
    );
}

#[sqlx::test(migrations = false)]
async fn a_build_in_another_database_does_not_hide_an_invalid_index(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = unprivileged_migrator(&pool).await;
    leave_invalid_index(&pool, "public").await;
    let other = format!("other_{}", std::process::id());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {other}")))
        .execute(&pool)
        .await
        .unwrap();
    let elsewhere = PgPool::connect_with(pool.connect_options().as_ref().clone().database(&other))
        .await
        .unwrap();
    sqlx::query("CREATE TABLE probe (a INT)")
        .execute(&elsewhere)
        .await
        .unwrap();
    let mut writer = elsewhere.begin().await.unwrap();
    sqlx::query("LOCK TABLE probe IN ROW EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();
    let build = start_build(
        &elsewhere,
        "CREATE INDEX CONCURRENTLY probe_idx ON probe (a)",
    );
    until_building(&elsewhere).await;

    let output = migrate(&url);
    writer.rollback().await.unwrap();
    build.await.unwrap();
    elsewhere.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE {other}")))
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
}

/// A migrate run against `url` whose build may take as long as the test holds it open.
fn patient_migrate(url: &str) -> (Scratch, Command) {
    let scratch = Scratch::new();
    let command = scratch.service(
        &["migrate"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", url),
            ("DATABASE_STATEMENT_TIMEOUT", "60s"),
        ],
    );
    (scratch, command)
}

/// Starts a second run while a build is held open, waits well past the deadlock timeout of
/// PostgreSQL, releases the build and expects the run to succeed and the index to be valid.
async fn second_run_leaves_the_build_alone(
    pool: &PgPool,
    url: &str,
    writer: Transaction<'static, Postgres>,
) {
    let (_scratch, mut second) = patient_migrate(url);
    let second = tokio::task::spawn_blocking(move || second.output().unwrap());
    tokio::time::sleep(Duration::from_secs(4)).await;
    writer.rollback().await.unwrap();
    let second = second.await.unwrap();

    assert!(second.status.success(), "{}", stderr(&second));
    assert!(index_is_valid(pool).await);
}

#[sqlx::test(migrations = false)]
async fn a_second_run_does_not_cancel_the_build_of_the_first(pool: PgPool) {
    MIGRATOR
        .run_to(BEFORE_CONCURRENT_INDEX, &pool)
        .await
        .unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;
    let (_scratch, mut first) = patient_migrate(&url);
    let first = tokio::task::spawn_blocking(move || first.output().unwrap());
    until_building(&pool).await;

    second_run_leaves_the_build_alone(&pool, &url, writer).await;

    let first = first.await.unwrap();
    assert!(first.status.success(), "{}", stderr(&first));
}

#[sqlx::test(migrations = false)]
async fn a_retry_after_a_killed_run_does_not_cancel_the_build_it_left_running(pool: PgPool) {
    MIGRATOR
        .run_to(BEFORE_CONCURRENT_INDEX, &pool)
        .await
        .unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;
    let (_scratch, mut command) = patient_migrate(&url);
    let mut first = command.stdout(Stdio::null()).spawn().unwrap();
    until_building(&pool).await;
    first.kill().unwrap();
    first.wait().unwrap();

    second_run_leaves_the_build_alone(&pool, &url, writer).await;
}

#[sqlx::test(migrations = false)]
async fn a_run_gives_up_on_the_lock_of_another_after_the_statement_timeout(pool: PgPool) {
    let url = direct_database_url(&pool).await;
    // The lock belongs to a session, which a pooler may end while the holder is idle.
    let mut holder = PgConnection::connect(&url).await.unwrap();
    holder.lock().await.unwrap();

    let output = Scratch::new().run(
        &["migrate"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", &url),
            ("DATABASE_STATEMENT_TIMEOUT", "2s"),
        ],
    );
    holder.unlock().await.unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("lock timeout"),
        "{}",
        stderr(&output)
    );
}

/// A rebuild of the whole table names its TOAST table while it waits.
#[sqlx::test(migrations = false)]
async fn a_table_that_is_being_rebuilt_is_reported_as_in_progress(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    let writer = open_writer(&pool).await;
    let build = start_build(&pool, "REINDEX TABLE CONCURRENTLY oauth2_refresh_tokens");
    until_building(&pool).await;

    let output = migrate(&url);
    writer.rollback().await.unwrap();
    build.await.unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("is still being built by another session"),
        "{}",
        stderr(&output)
    );
}

/// A migration that did not finish is dirty, whether this release knows it or a newer one brought it:
/// `migrate` fails and repairs nothing by itself.
#[sqlx::test(migrations = false)]
async fn a_dirty_migration_is_refused_and_left_as_it_is(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let url = direct_database_url(&pool).await;
    let newest = MIGRATOR.iter().map(|known| known.version).max().unwrap();
    let unknown = newest.checked_add(1).unwrap();
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES ($1, 'newer', TRUE, '\\x00', 0)",
    )
    .bind(unknown)
    .execute(&pool)
    .await
    .unwrap();

    for dirty in [newest, unknown] {
        sqlx::query("UPDATE _sqlx_migrations SET success = version <> $1")
            .bind(dirty)
            .execute(&pool)
            .await
            .unwrap();
        let before = history(&pool).await;

        let output = migrate(&url);

        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(stderr(&output).contains(&dirty.to_string()));
        assert_eq!(history(&pool).await, before);
    }
}

/// Every applied migration with whether it finished.
async fn history(pool: &PgPool) -> Vec<(i64, bool)> {
    sqlx::query_as("SELECT version, success FROM _sqlx_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap()
}
