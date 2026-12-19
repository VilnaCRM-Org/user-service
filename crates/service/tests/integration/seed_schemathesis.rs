//! `service seed-schemathesis`, built with the `test-fixtures` feature, against a database of its own.

#![cfg(feature = "test-fixtures")]

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{Scratch, database_url, stderr, stdout};

const ACTOR_ID: &str = "0190f3a0-0000-7000-8000-000000000001";
const TARGET_ID: &str = "0190f3a0-0000-7000-8000-000000000002";

async fn users(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn it_stores_two_confirmed_accounts_with_a_hashed_password(pool: PgPool) {
    let url = database_url(&pool).await;

    let output = Scratch::new().run(
        &["seed-schemathesis"],
        &[("APP_ENV", "schemathesis"), ("DATABASE_URL", &url)],
    );

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!("seeded Schemathesis accounts {ACTOR_ID} {TARGET_ID}\n")
    );
    let rows: Vec<(String, bool, String)> =
        sqlx::query_as("SELECT id::text, confirmed, password FROM users ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, ACTOR_ID);
    assert_eq!(rows[1].0, TARGET_ID);
    for (_, confirmed, password) in &rows {
        assert!(confirmed);
        assert!(password.starts_with("$argon2id$"));
    }
}

async fn hashes(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT password FROM users ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn running_it_again_replaces_the_accounts(pool: PgPool) {
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "test"), ("DATABASE_URL", url.as_str())];

    let first = scratch.run(&["seed-schemathesis"], &variables);
    let before = hashes(&pool).await;
    let second = scratch.run(&["seed-schemathesis"], &variables);
    let after = hashes(&pool).await;

    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(users(&pool).await, 2);
    // The salts of Argon2 differ, so a different hash proves that the rows were rewritten.
    assert_eq!(before.len(), 2);
    assert_eq!(after.len(), 2);
    for (old, new) in before.iter().zip(&after) {
        assert_ne!(old, new);
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn outside_a_fixture_environment_it_refuses_and_writes_nothing(pool: PgPool) {
    let url = database_url(&pool).await;
    let scratch = Scratch::new();

    let production = scratch.run(
        &["seed-schemathesis"],
        &[("APP_ENV", "prod"), ("DATABASE_URL", &url)],
    );
    let unset = scratch.run(&["seed-schemathesis"], &[("DATABASE_URL", &url)]);

    for output in [&production, &unset] {
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(stdout(output), "");
        assert!(
            stderr(output).starts_with("error: `service seed-schemathesis` runs only with APP_ENV")
        );
    }
    assert_eq!(users(&pool).await, 0);
}

#[sqlx::test(migrations = false)]
async fn without_the_tables_it_fails(pool: PgPool) {
    let url = database_url(&pool).await;

    let output = Scratch::new().run(
        &["seed-schemathesis"],
        &[("APP_ENV", "test"), ("DATABASE_URL", &url)],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with("error: "));
}
