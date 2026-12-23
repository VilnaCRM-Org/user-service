//! `service migrate` and `service migrate revert` against a database of its own.

use std::fs::File;
use std::process::Stdio;
use std::time::Duration;

use shared_infrastructure::persistence::migrator::MIGRATOR;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::Instant;

use crate::support::{
    DEAD_DATABASE_URL, Scratch, direct_database_url, silent_listener, stderr, stdout,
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
async fn an_index_that_a_lock_timeout_left_invalid_fails_every_later_run_until_it_is_repaired(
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
        ("DATABASE_LOCK_TIMEOUT", "1s"),
    ];
    let writer = open_writer(&pool).await;
    let timed_out = scratch.run(&["migrate"], &variables);
    writer.rollback().await.unwrap();
    assert_eq!(timed_out.status.code(), Some(1));
    assert!(stderr(&timed_out).contains("lock timeout"));

    // The retry skips the index by its name and records the migration; the next run has nothing
    // pending. Both must say that the index is broken.
    for _ in 0..2 {
        let retry = scratch.run(&["migrate"], &variables);
        assert_eq!(retry.status.code(), Some(1), "{}", stdout(&retry));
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
         WHERE datname = current_database() AND index_relid <> 0)",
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
