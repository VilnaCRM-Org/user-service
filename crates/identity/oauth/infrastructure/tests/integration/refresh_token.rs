//! The refresh tokens against PostgreSQL.

use std::sync::Arc;
use std::time::Duration;

use oauth_domain::repository::{AccessTokenRepository as _, RefreshTokenRepository as _};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::refresh_token::PgRefreshTokenRepository;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{access_token, after, client_id, clock, refresh_token, token_id};

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_saved_token_is_found_as_it_was_saved(pool: PgPool) {
    let (_clock, port) = clock();
    let access = PgAccessTokenRepository::new(pool.clone(), Arc::clone(&port));
    let refresh = PgRefreshTokenRepository::new(pool, port);
    access
        .save(&access_token("a1", "alpha", None))
        .await
        .unwrap();
    let saved = refresh_token("r1", Some("a1"))
        .with_owner(client_id("alpha"), Some("ann@example.com".to_owned()))
        .with_authorization_code(Some(token_id("c1")));

    refresh.save(&saved).await.unwrap();

    assert_eq!(refresh.find(&token_id("r1")).await.unwrap(), Some(saved));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_cannot_name_an_access_token_that_does_not_exist(pool: PgPool) {
    let (_clock, port) = clock();
    let refresh = PgRefreshTokenRepository::new(pool, port);

    assert!(
        refresh
            .save(&refresh_token("r1", Some("missing")))
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn saving_again_replaces_the_token(pool: PgPool) {
    let (_clock, port) = clock();
    let refresh = PgRefreshTokenRepository::new(pool, port);
    refresh.save(&refresh_token("r1", None)).await.unwrap();
    let mut used = refresh_token("r1", None);
    used.revoked = true;

    refresh.save(&used).await.unwrap();

    assert_eq!(refresh.find(&token_id("r1")).await.unwrap(), Some(used));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_token_is_not_found_and_is_cleared_alone(pool: PgPool) {
    let (clock, port) = clock();
    let refresh = PgRefreshTokenRepository::new(pool, port);
    refresh.save(&refresh_token("r-old", None)).await.unwrap();
    clock.advance(Duration::from_hours(24 * 29));
    let mut new = refresh_token("r-new", None);
    new.expiry = after(Duration::from_hours(24 * 59));
    refresh.save(&new).await.unwrap();
    clock.advance(Duration::from_hours(25));

    let found = refresh.find(&token_id("r-old")).await.unwrap();
    let cleared = refresh.clear_expired().await.unwrap();

    assert_eq!(found, None);
    assert_eq!(cleared, 1);
    assert!(refresh.find(&token_id("r-new")).await.unwrap().is_some());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_is_revoked_once(pool: PgPool) {
    let (_clock, port) = clock();
    let refresh = PgRefreshTokenRepository::new(pool, port);
    refresh.save(&refresh_token("r1", None)).await.unwrap();

    let first = refresh.revoke(&token_id("r1")).await.unwrap();
    let second = refresh.revoke(&token_id("r1")).await.unwrap();

    assert!(first);
    assert!(!second);
    assert!(
        refresh
            .find(&token_id("r1"))
            .await
            .unwrap()
            .unwrap()
            .revoked
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_or_expired_token_is_not_revoked(pool: PgPool) {
    let (clock, port) = clock();
    let refresh = PgRefreshTokenRepository::new(pool, port);
    refresh.save(&refresh_token("r1", None)).await.unwrap();
    clock.advance(Duration::from_hours(24 * 31));

    assert!(!refresh.revoke(&token_id("missing")).await.unwrap());
    assert!(!refresh.revoke(&token_id("r1")).await.unwrap());
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_tables_fails_every_operation(pool: PgPool) {
    let (_clock, port) = clock();
    let refresh = PgRefreshTokenRepository::new(pool, port);

    assert!(refresh.find(&token_id("r1")).await.is_err());
    assert!(refresh.save(&refresh_token("r1", None)).await.is_err());
    assert!(refresh.clear_expired().await.is_err());
    assert!(refresh.revoke(&token_id("r1")).await.is_err());
}
