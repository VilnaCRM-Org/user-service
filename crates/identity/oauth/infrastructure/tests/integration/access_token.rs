//! The access tokens against PostgreSQL.

use std::sync::Arc;
use std::time::Duration;

use oauth_domain::repository::{AccessTokenRepository as _, RefreshTokenRepository as _};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::refresh_token::PgRefreshTokenRepository;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{access_token, after, clock, refresh_token, token_id};

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_saved_token_is_found_as_it_was_saved(pool: PgPool) {
    let (_clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool, port);
    let saved = access_token("t1", "alpha", Some("user@example.com"));

    tokens.save(&saved).await.unwrap();

    assert_eq!(tokens.find(&token_id("t1")).await.unwrap(), Some(saved));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_without_a_user_is_found_without_one(pool: PgPool) {
    let (_clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool, port);
    let saved = access_token("t1", "alpha", None);

    tokens.save(&saved).await.unwrap();

    assert_eq!(tokens.find(&token_id("t1")).await.unwrap(), Some(saved));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn saving_again_replaces_the_token(pool: PgPool) {
    let (_clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool, port);
    tokens
        .save(&access_token("t1", "alpha", None))
        .await
        .unwrap();
    let mut revoked = access_token("t1", "alpha", None);
    revoked.revoked = true;

    tokens.save(&revoked).await.unwrap();

    assert_eq!(tokens.find(&token_id("t1")).await.unwrap(), Some(revoked));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_token_is_not_found_before_the_reaper_removes_it(pool: PgPool) {
    let (clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool.clone(), port);
    tokens
        .save(&access_token("t1", "alpha", None))
        .await
        .unwrap();

    clock.advance(Duration::from_hours(1));

    assert_eq!(tokens.find(&token_id("t1")).await.unwrap(), None);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth2_access_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn clearing_removes_the_expired_tokens_and_unlinks_their_refresh_tokens(pool: PgPool) {
    let (clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool.clone(), Arc::clone(&port));
    let refresh = PgRefreshTokenRepository::new(pool, port);
    tokens
        .save(&access_token("old", "alpha", None))
        .await
        .unwrap();
    refresh
        .save(&refresh_token("r-old", Some("old")))
        .await
        .unwrap();
    clock.advance(Duration::from_mins(30));
    let mut fresh = access_token("fresh", "alpha", None);
    fresh.expiry = after(Duration::from_mins(90));
    tokens.save(&fresh).await.unwrap();
    refresh
        .save(&refresh_token("r-fresh", Some("fresh")))
        .await
        .unwrap();
    clock.advance(Duration::from_mins(31));

    let cleared = tokens.clear_expired().await.unwrap();

    assert_eq!(cleared, 1);
    assert_eq!(
        refresh
            .find(&token_id("r-old"))
            .await
            .unwrap()
            .unwrap()
            .access_token,
        None
    );
    assert_eq!(
        refresh
            .find(&token_id("r-fresh"))
            .await
            .unwrap()
            .unwrap()
            .access_token,
        Some(token_id("fresh"))
    );
    assert!(tokens.find(&token_id("fresh")).await.unwrap().is_some());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn clearing_with_nothing_expired_removes_nothing(pool: PgPool) {
    let (_clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool, port);
    tokens
        .save(&access_token("t1", "alpha", None))
        .await
        .unwrap();

    assert_eq!(tokens.clear_expired().await.unwrap(), 0);
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_tables_fails_every_operation(pool: PgPool) {
    let (_clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool, port);

    assert!(tokens.find(&token_id("t1")).await.is_err());
    assert!(
        tokens
            .save(&access_token("t1", "alpha", None))
            .await
            .is_err()
    );
    assert!(tokens.clear_expired().await.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_stored_row_the_model_refuses_is_a_store_error(pool: PgPool) {
    sqlx::query(
        "INSERT INTO oauth2_access_tokens (identifier, expiry, scopes, client) \
         VALUES ('t1', '2999-01-01', '{\"a\":1}', 'alpha')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (_clock, port) = clock();
    let tokens = PgAccessTokenRepository::new(pool, port);

    assert!(tokens.find(&token_id("t1")).await.is_err());
}
