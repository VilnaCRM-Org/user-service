//! `service register-oauth-client` against a database of its own.

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{Scratch, database_url, stderr, stdout};

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const OTHER_SECRET: &str = "fedcba9876543210fedcba9876543210";

type Row = (String, String, String, String, bool);

async fn row(pool: &PgPool) -> Row {
    sqlx::query_as(
        "SELECT name, secret, grants::text, scopes::text, active FROM oauth2_clients \
         WHERE identifier = 'smoke-1'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

fn register(url: &str, name: &str, secret: &str) -> std::process::Output {
    Scratch::new().run(
        &["register-oauth-client", "--name", name],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", url),
            ("REGISTER_CLIENT_ID", "smoke-1"),
            ("REGISTER_CLIENT_SECRET", secret),
        ],
    )
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn it_creates_the_client_and_a_second_run_updates_it(pool: PgPool) {
    let url = database_url(&pool).await;

    let created = register(&url, "Smoke test", SECRET);
    let first = row(&pool).await;
    let updated = register(&url, "Smoke test", OTHER_SECRET);
    let second = row(&pool).await;

    for output in [&created, &updated] {
        assert!(output.status.success(), "{}", stderr(output));
        assert_eq!(stdout(output), "registered OAuth client smoke-1\n");
    }
    assert_eq!(first.0, "Smoke test");
    assert_eq!(first.2, r#"["client_credentials"]"#);
    assert_eq!(first.3, r#"["email"]"#);
    assert!(first.4);
    assert_ne!(first.1, SECRET);
    assert_ne!(first.1, second.1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_client_that_was_switched_off_stays_off(pool: PgPool) {
    let url = database_url(&pool).await;
    assert!(register(&url, "Smoke test", SECRET).status.success());
    sqlx::query("UPDATE oauth2_clients SET active = FALSE")
        .execute(&pool)
        .await
        .unwrap();

    assert!(register(&url, "Smoke test", SECRET).status.success());

    assert!(!row(&pool).await.4);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_client_with_another_name_is_not_taken_over(pool: PgPool) {
    let url = database_url(&pool).await;
    assert!(register(&url, "Partner", SECRET).status.success());
    let before = row(&pool).await;

    let refused = register(&url, "Smoke test", OTHER_SECRET);

    assert_eq!(refused.status.code(), Some(1));
    assert!(stderr(&refused).contains("another name"));
    assert_eq!(row(&pool).await, before);
}
