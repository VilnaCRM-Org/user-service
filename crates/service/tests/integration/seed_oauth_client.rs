//! `service seed-oauth-client`, built with the `test-fixtures` feature, against a database of its own.

#![cfg(feature = "test-fixtures")]

use oauth_domain::repository::ClientRepository as _;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{Scratch, database_url, stderr, stdout};

const CLIENT_ID: &str = "dc0bc6323f16fecd4224a3860ca894c5";
const CLIENT_SECRET: &str = "8897b24436ac63e457fbd7d0bd5b678686c0cb214ef92fa9e8464fc7";

async fn clients(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM oauth2_clients")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn it_creates_the_client_and_stores_its_secret_hashed(pool: PgPool) {
    let url = database_url(&pool).await;

    let output = Scratch::new().run(
        &["seed-oauth-client"],
        &[("APP_ENV", "test"), ("DATABASE_URL", &url)],
    );

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!("seeded OAuth client {CLIENT_ID}\n")
    );
    let stored: String =
        sqlx::query_scalar("SELECT secret FROM oauth2_clients WHERE identifier = $1")
            .bind(CLIENT_ID)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(stored, CLIENT_SECRET);
    let client = PgClientRepository::new(pool)
        .find(&oauth_domain::client::ClientId::parse(CLIENT_ID).unwrap())
        .await
        .unwrap()
        .unwrap();
    assert!(oauth_domain::secret::ClientSecretHasher::matches(
        &Sha256ClientSecrets::new(),
        CLIENT_SECRET,
        &client.secret.unwrap()
    ));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn running_it_again_replaces_the_client(pool: PgPool) {
    let url = database_url(&pool).await;
    let scratch = Scratch::new();
    let variables = [("APP_ENV", "schemathesis"), ("DATABASE_URL", url.as_str())];

    let first = scratch.run(&["seed-oauth-client"], &variables);
    let second = scratch.run(&["seed-oauth-client"], &variables);

    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(clients(&pool).await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn outside_a_fixture_environment_it_refuses_and_writes_nothing(pool: PgPool) {
    let url = database_url(&pool).await;
    let scratch = Scratch::new();

    let production = scratch.run(
        &["seed-oauth-client"],
        &[("APP_ENV", "prod"), ("DATABASE_URL", &url)],
    );
    let unset = scratch.run(&["seed-oauth-client"], &[("DATABASE_URL", &url)]);

    for output in [&production, &unset] {
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(stdout(output), "");
        assert!(
            stderr(output).starts_with("error: `service seed-oauth-client` runs only with APP_ENV")
        );
    }
    assert_eq!(clients(&pool).await, 0);
}

#[sqlx::test(migrations = false)]
async fn without_the_tables_it_fails(pool: PgPool) {
    let url = database_url(&pool).await;

    let output = Scratch::new().run(
        &["seed-oauth-client"],
        &[("APP_ENV", "load"), ("DATABASE_URL", &url)],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with("error: "));
}
