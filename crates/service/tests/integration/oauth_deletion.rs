//! The deletion of an account revokes the OAuth credentials of the user, in the same transaction.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use oauth_domain::client::{Client, ClientId};
use oauth_domain::code::AuthorizationCode;
use oauth_domain::repository::{
    AccessTokenRepository as _, AuthorizationCodeRepository as _, ClientRepository as _,
    RefreshTokenRepository as _,
};
use oauth_domain::scope::Scope;
use oauth_domain::token::{AccessToken, RefreshToken, TokenId};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::authorization_code::PgAuthorizationCodeRepository;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::persistence::refresh_token::PgRefreshTokenRepository;
use service::oauth_deletion::OAuthCredentialsCleanup;
use shared_domain::Clock;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use test_support::users::record;
use user_domain::deletion::{AccountRemoval, AccountRemover as _, UserDeletionCleanup};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{PgAccountRemover, PgUserRepository};

/// The instant of the test.
pub(crate) fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(498_514))
        .unwrap()
}

pub(crate) const ANN: &str = "ann@example.com";
pub(crate) const BOB: &str = "bob@example.com";

fn id(text: &str) -> TokenId {
    TokenId::parse(text).unwrap()
}

fn later(clock: &Arc<dyn Clock>) -> SystemTime {
    clock.now().checked_add(Duration::from_hours(1)).unwrap()
}

/// A user with an access token, a code and a refresh token.
pub(crate) async fn issue(pool: &PgPool, clock: &Arc<dyn Clock>, suffix: &str, email: &str) {
    let client = ClientId::parse("alpha").unwrap();
    let expiry = later(clock);
    PgAccessTokenRepository::new(pool.clone(), Arc::clone(clock))
        .save(&AccessToken::new(
            id(&format!("access-{suffix}")),
            expiry,
            client.clone(),
            Some(email.to_owned()),
            vec![Scope::Email],
        ))
        .await
        .unwrap();
    PgAuthorizationCodeRepository::new(pool.clone(), Arc::clone(clock))
        .save(&AuthorizationCode::new(
            id(&format!("code-{suffix}")),
            expiry,
            client,
            Some(email.to_owned()),
            vec![Scope::Email],
        ))
        .await
        .unwrap();
    PgRefreshTokenRepository::new(pool.clone(), Arc::clone(clock))
        .save(&RefreshToken::new(
            id(&format!("refresh-{suffix}")),
            expiry,
            Some(id(&format!("access-{suffix}"))),
        ))
        .await
        .unwrap();
}

pub(crate) async fn revoked(pool: &PgPool, clock: &Arc<dyn Clock>, suffix: &str) -> [bool; 3] {
    [
        PgAccessTokenRepository::new(pool.clone(), Arc::clone(clock))
            .find(&id(&format!("access-{suffix}")))
            .await
            .unwrap()
            .unwrap()
            .revoked,
        PgAuthorizationCodeRepository::new(pool.clone(), Arc::clone(clock))
            .find(&id(&format!("code-{suffix}")))
            .await
            .unwrap()
            .unwrap()
            .revoked,
        PgRefreshTokenRepository::new(pool.clone(), Arc::clone(clock))
            .find(&id(&format!("refresh-{suffix}")))
            .await
            .unwrap()
            .unwrap()
            .revoked,
    ]
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_an_account_revokes_its_credentials_and_only_its_credentials(pool: PgPool) {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(now()));
    let store = Arc::new(FakeKeyValueStore::new(Arc::clone(&clock)));
    let users = PgUserRepository::new(pool.clone());
    let remover = PgAccountRemover::new(
        pool.clone(),
        CachedUserRepository::new(Arc::new(users.clone()), store),
    );
    PgClientRepository::new(pool.clone())
        .save(&Client::new(
            ClientId::parse("alpha").unwrap(),
            "Alpha".to_owned(),
            None,
        ))
        .await
        .unwrap();
    let owner = User::restore(record("00000000-0000-4000-8000-000000000001", ANN));
    users.save(&owner).await.unwrap();
    issue(&pool, &clock, "ann", ANN).await;
    issue(&pool, &clock, "bob", BOB).await;
    for email in [ANN, BOB] {
        sqlx::query(
            "INSERT INTO oauth2_family_generations (user_identifier, client, generation) \
             VALUES ($1, 'alpha', 3)",
        )
        .bind(email)
        .execute(&pool)
        .await
        .unwrap();
    }
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(OAuthCredentialsCleanup)];

    remover
        .remove(
            &AccountRemoval {
                user: owner,
                revoked_at: now(),
                outbox: Vec::new(),
            },
            &cleanups,
        )
        .await
        .unwrap();

    assert_eq!(revoked(&pool, &clock, "ann").await, [true, true, true]);
    assert_eq!(revoked(&pool, &clock, "bob").await, [false, false, false]);
    let families: Vec<String> =
        sqlx::query_scalar("SELECT user_identifier FROM oauth2_family_generations")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(families, [BOB]);
    assert_eq!(
        users
            .find_by_id("00000000-0000-4000-8000-000000000001")
            .await
            .unwrap()
            .map(|user| user.email().to_owned()),
        None
    );
}
