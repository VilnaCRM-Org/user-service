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

#[sqlx::test(migrations = false)]
async fn apply_runs_a_pending_migration_once(pool: PgPool) {
    let first = apply(&pool, &FIXTURE).await.unwrap();
    let second = apply(&pool, &FIXTURE).await.unwrap();

    assert_eq!(first, 1);
    assert_eq!(second, 0);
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
