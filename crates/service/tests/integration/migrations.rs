//! `apply` and `revert` against a database of their own, with a migrator that has one
//! reversible migration: the migrations of the service are empty until the feature stories add
//! theirs.

use service::command::migrate::{apply, revert};
use sqlx::PgPool;
use sqlx::migrate::Migrator;

static FIXTURE: Migrator = sqlx::migrate!("./tests/fixtures/migrations");

const VERSION: i64 = 20_260_101_000_000;

async fn table_exists(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT to_regclass('migration_fixture') IS NOT NULL")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Records `version` as applied by a release that the migrator does not know.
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

#[sqlx::test(migrations = false)]
async fn apply_runs_a_pending_migration_once(pool: PgPool) {
    let first = apply(&pool, &FIXTURE).await.unwrap();
    let second = apply(&pool, &FIXTURE).await.unwrap();

    assert_eq!(first.count, 1);
    assert_eq!(second.count, 0);
    assert!(first.newer.is_empty() && second.newer.is_empty());
    assert!(table_exists(&pool).await);
}

#[sqlx::test(migrations = false)]
async fn apply_refuses_a_gap_before_it_runs_a_pending_migration(pool: PgPool) {
    apply(&pool, &FIXTURE).await.unwrap();
    revert(&pool, &FIXTURE).await.unwrap();
    record_unknown(&pool, VERSION - 1).await;

    let error = apply(&pool, &FIXTURE).await.unwrap_err().to_string();

    assert_eq!(
        error,
        format!(
            "migration {} was previously applied but is missing in the resolved migrations",
            VERSION - 1
        )
    );
    assert!(!table_exists(&pool).await);
}

#[sqlx::test(migrations = false)]
async fn apply_still_runs_a_pending_migration_when_the_database_is_ahead(pool: PgPool) {
    apply(&pool, &FIXTURE).await.unwrap();
    revert(&pool, &FIXTURE).await.unwrap();
    record_unknown(&pool, VERSION + 1).await;

    let applied = apply(&pool, &FIXTURE).await.unwrap();

    assert_eq!(applied.count, 1);
    assert_eq!(applied.newer, [VERSION + 1]);
    assert!(table_exists(&pool).await);
}

#[sqlx::test(migrations = false)]
async fn revert_undoes_the_latest_migration_and_then_has_nothing_left(pool: PgPool) {
    apply(&pool, &FIXTURE).await.unwrap();

    let first = revert(&pool, &FIXTURE).await.unwrap();
    let second = revert(&pool, &FIXTURE).await.unwrap();

    assert_eq!(first, Some(VERSION));
    assert_eq!(second, None);
    assert!(!table_exists(&pool).await);
}
