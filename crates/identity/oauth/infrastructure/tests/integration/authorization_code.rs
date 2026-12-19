//! The authorization codes against PostgreSQL.

use std::time::Duration;

use oauth_domain::repository::AuthorizationCodeRepository as _;
use oauth_infrastructure::persistence::authorization_code::PgAuthorizationCodeRepository;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{clock, code, token_id};

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_saved_code_is_found_as_it_was_saved(pool: PgPool) {
    let (_clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool, port);
    let saved = code("c1", "alpha", Some("user@example.com"));

    codes.save(&saved).await.unwrap();

    assert_eq!(codes.find(&token_id("c1")).await.unwrap(), Some(saved));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn saving_again_replaces_the_code(pool: PgPool) {
    let (_clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool, port);
    codes.save(&code("c1", "alpha", None)).await.unwrap();
    let mut used = code("c1", "alpha", None);
    used.revoked = true;

    codes.save(&used).await.unwrap();

    assert_eq!(codes.find(&token_id("c1")).await.unwrap(), Some(used));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_code_is_not_found_and_is_cleared(pool: PgPool) {
    let (clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool.clone(), port);
    codes.save(&code("c1", "alpha", None)).await.unwrap();
    clock.advance(Duration::from_mins(11));

    let found = codes.find(&token_id("c1")).await.unwrap();
    let cleared = codes.clear_expired().await.unwrap();

    assert_eq!(found, None);
    assert_eq!(cleared, 1);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth2_authorization_codes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_code_is_claimed_once_even_by_concurrent_requests(pool: PgPool) {
    let (_clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool, port);
    codes.save(&code("c1", "alpha", None)).await.unwrap();
    let id = token_id("c1");

    let (first, second) = tokio::join!(codes.revoke(&id), codes.revoke(&id));

    assert_eq!(
        [first.unwrap(), second.unwrap()]
            .iter()
            .filter(|won| **won)
            .count(),
        1
    );
    assert!(codes.find(&id).await.unwrap().unwrap().revoked);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_or_expired_code_is_not_claimed(pool: PgPool) {
    let (clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool, port);
    codes.save(&code("c1", "alpha", None)).await.unwrap();
    clock.advance(Duration::from_mins(11));

    assert!(!codes.revoke(&token_id("missing")).await.unwrap());
    assert!(!codes.revoke(&token_id("c1")).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_code_of_a_removed_client_stays_valid_until_it_expires(pool: PgPool) {
    let (_clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool, port);
    codes
        .save(&code("c1", "never-registered", None))
        .await
        .unwrap();

    assert!(codes.find(&token_id("c1")).await.unwrap().is_some());
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_tables_fails_every_operation(pool: PgPool) {
    let (_clock, port) = clock();
    let codes = PgAuthorizationCodeRepository::new(pool, port);

    assert!(codes.find(&token_id("c1")).await.is_err());
    assert!(codes.save(&code("c1", "alpha", None)).await.is_err());
    assert!(codes.clear_expired().await.is_err());
    assert!(codes.revoke(&token_id("c1")).await.is_err());
}
