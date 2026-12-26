//! Revoking credentials, and the guarantees of the schema, against PostgreSQL.

use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use oauth_domain::client::ClientId;
use oauth_domain::repository::{
    AccessTokenRepository as _, AuthorizationCodeRepository as _, ClientRepository as _,
    CredentialsRevoker as _, OAuthStoreError, RefreshTokenRepository as _,
};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::authorization_code::PgAuthorizationCodeRepository;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::persistence::credentials_revoker::PgCredentialsRevoker;
use oauth_infrastructure::persistence::refresh_token::PgRefreshTokenRepository;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{access_token, client, client_id, clock, code, refresh_token, token_id};

/// Revokes the client within a time limit: a batch loop that no longer ends aborts the test process
/// instead of hanging it. A timer of the runtime would not do, as such a loop may never yield to it.
async fn revoke_client(
    revoker: &PgCredentialsRevoker,
    client: &ClientId,
) -> Result<(), OAuthStoreError> {
    let (done, waiting) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if waiting.recv_timeout(Duration::from_secs(60)) == Err(RecvTimeoutError::Timeout) {
            eprintln!("the revocation of a client does not end");
            std::process::abort();
        }
    });
    let result = revoker.revoke_for_client(client).await;
    drop(done);
    result
}

struct Store {
    clients: PgClientRepository,
    access: PgAccessTokenRepository,
    codes: PgAuthorizationCodeRepository,
    refresh: PgRefreshTokenRepository,
    revoker: PgCredentialsRevoker,
}

fn store(pool: &PgPool) -> Store {
    let (_clock, port) = clock();
    Store {
        clients: PgClientRepository::new(pool.clone()),
        access: PgAccessTokenRepository::new(pool.clone(), Arc::clone(&port)),
        codes: PgAuthorizationCodeRepository::new(pool.clone(), Arc::clone(&port)),
        refresh: PgRefreshTokenRepository::new(pool.clone(), port),
        revoker: PgCredentialsRevoker::new(pool.clone()),
    }
}

/// Two users of two clients, each with an access token, a code and a refresh token.
async fn seed(store: &Store) {
    store.clients.save(&client("alpha")).await.unwrap();
    store.clients.save(&client("beta")).await.unwrap();
    for (suffix, client, user) in [
        ("a", "alpha", "ann@example.com"),
        ("b", "beta", "bob@example.com"),
    ] {
        store
            .access
            .save(&access_token(&format!("t-{suffix}"), client, Some(user)))
            .await
            .unwrap();
        store
            .codes
            .save(&code(&format!("c-{suffix}"), client, Some(user)))
            .await
            .unwrap();
        store
            .refresh
            .save(
                &refresh_token(&format!("r-{suffix}"), Some(&format!("t-{suffix}")))
                    .with_owner(client_id(client), Some(user.to_owned())),
            )
            .await
            .unwrap();
    }
}

async fn revoked(store: &Store, suffix: &str) -> [bool; 3] {
    [
        store
            .access
            .find(&token_id(&format!("t-{suffix}")))
            .await
            .unwrap()
            .unwrap()
            .revoked,
        store
            .codes
            .find(&token_id(&format!("c-{suffix}")))
            .await
            .unwrap()
            .unwrap()
            .revoked,
        store
            .refresh
            .find(&token_id(&format!("r-{suffix}")))
            .await
            .unwrap()
            .unwrap()
            .revoked,
    ]
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_user_revokes_the_tokens_codes_and_refresh_tokens_of_that_user_only(
    pool: PgPool,
) {
    let store = store(&pool);
    seed(&store).await;

    store
        .revoker
        .revoke_for_user("ann@example.com")
        .await
        .unwrap();

    assert_eq!(revoked(&store, "a").await, [true, true, true]);
    assert_eq!(revoked(&store, "b").await, [false, false, false]);
}

/// A code with a chain of tokens: the access token and the refresh token of its redemption, and a
/// refresh token rotated from it whose access token is stored too; and a second, unrelated chain.
async fn seed_chains(store: &Store) {
    store.clients.save(&client("alpha")).await.unwrap();
    store.codes.save(&code("c-1", "alpha", None)).await.unwrap();
    store.codes.save(&code("c-2", "alpha", None)).await.unwrap();
    for (access, refresh, origin) in [
        ("t-1", "r-1", "c-1"),
        ("t-1b", "r-1b", "c-1"),
        ("t-2", "r-2", "c-2"),
    ] {
        store
            .access
            .save(&access_token(access, "alpha", None))
            .await
            .unwrap();
        store
            .refresh
            .save(
                &refresh_token(refresh, Some(access))
                    .with_owner(client_id("alpha"), None)
                    .with_authorization_code(Some(token_id(origin))),
            )
            .await
            .unwrap();
    }
}

async fn access_revoked(store: &Store, id: &str) -> bool {
    store
        .access
        .find(&token_id(id))
        .await
        .unwrap()
        .unwrap()
        .revoked
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_code_revokes_its_chain_and_only_its_chain(pool: PgPool) {
    let store = store(&pool);
    seed_chains(&store).await;

    store
        .revoker
        .revoke_for_authorization_code(&token_id("c-1"))
        .await
        .unwrap();

    for id in ["r-1", "r-1b"] {
        assert!(refresh_revoked(&store, id).await, "{id}");
    }
    for id in ["t-1", "t-1b"] {
        assert!(access_revoked(&store, id).await, "{id}");
    }
    assert!(!refresh_revoked(&store, "r-2").await);
    assert!(!access_revoked(&store, "t-2").await);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_code_is_replayed_once_its_revocation_ran(pool: PgPool) {
    let store = store(&pool);
    seed_chains(&store).await;
    let before = store
        .revoker
        .authorization_code_replayed(&token_id("c-1"))
        .await
        .unwrap();

    store
        .revoker
        .revoke_for_authorization_code(&token_id("c-1"))
        .await
        .unwrap();

    assert!(!before);
    assert!(
        store
            .revoker
            .authorization_code_replayed(&token_id("c-1"))
            .await
            .unwrap()
    );
    assert!(
        !store
            .revoker
            .authorization_code_replayed(&token_id("c-2"))
            .await
            .unwrap()
    );
    assert!(
        !store
            .revoker
            .authorization_code_replayed(&token_id("unknown"))
            .await
            .unwrap()
    );
}

/// The refresh tokens as they are once their access tokens were reaped or never stored.
async fn orphan_refresh_tokens(store: &Store, pool: &PgPool) {
    sqlx::query("DELETE FROM oauth2_access_tokens")
        .execute(pool)
        .await
        .unwrap();
    store
        .refresh
        .save(
            &refresh_token("r-none", None)
                .with_owner(client_id("alpha"), Some("ann@example.com".to_owned())),
        )
        .await
        .unwrap();
}

async fn refresh_revoked(store: &Store, id: &str) -> bool {
    store
        .refresh
        .find(&token_id(id))
        .await
        .unwrap()
        .unwrap()
        .revoked
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_user_reaches_refresh_tokens_whose_access_token_is_gone(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    orphan_refresh_tokens(&store, &pool).await;

    store
        .revoker
        .revoke_for_user("ann@example.com")
        .await
        .unwrap();

    assert!(refresh_revoked(&store, "r-a").await);
    assert!(refresh_revoked(&store, "r-none").await);
    assert!(!refresh_revoked(&store, "r-b").await);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_client_reaches_refresh_tokens_whose_access_token_is_gone(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    orphan_refresh_tokens(&store, &pool).await;

    revoke_client(&store.revoker, &client_id("alpha"))
        .await
        .unwrap();

    assert!(refresh_revoked(&store, "r-a").await);
    assert!(refresh_revoked(&store, "r-none").await);
    assert!(!refresh_revoked(&store, "r-b").await);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_token_without_an_owner_is_still_revoked_through_its_access_token(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    store
        .refresh
        .save(&refresh_token("r-old", Some("t-a")))
        .await
        .unwrap();

    store
        .revoker
        .revoke_for_user("ann@example.com")
        .await
        .unwrap();

    assert!(refresh_revoked(&store, "r-old").await);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_user_with_no_credentials_changes_nothing(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;

    store
        .revoker
        .revoke_for_user("nobody@example.com")
        .await
        .unwrap();

    assert_eq!(revoked(&store, "a").await, [false, false, false]);
    assert_eq!(revoked(&store, "b").await, [false, false, false]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_client_revokes_what_was_issued_to_that_client_only(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;

    revoke_client(&store.revoker, &client_id("beta"))
        .await
        .unwrap();

    assert_eq!(revoked(&store, "a").await, [false, false, false]);
    assert_eq!(revoked(&store, "b").await, [true, true, true]);
}

/// More tokens than one batch holds, among them refresh tokens that only their access token, or
/// only their own client, leads to.
#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_client_goes_on_until_nothing_is_left(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    for statement in [
        "INSERT INTO oauth2_access_tokens (identifier, expiry, revoked, client) \
         SELECT 'many-' || n, now() + interval '1 hour', n % 5 = 0, 'alpha' \
         FROM generate_series(1, 12000) n",
        "INSERT INTO oauth2_refresh_tokens (identifier, expiry, access_token) \
         SELECT 'by-token-' || n, now() + interval '1 hour', 'many-' || n \
         FROM generate_series(1, 12000) n",
        "INSERT INTO oauth2_refresh_tokens (identifier, expiry, client) \
         SELECT 'by-client-' || n, now() + interval '1 hour', 'alpha' \
         FROM generate_series(1, 6000) n",
        "INSERT INTO oauth2_authorization_codes (identifier, expiry, client) \
         SELECT 'many-' || n, now() + interval '1 hour', 'alpha' \
         FROM generate_series(1, 6000) n",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }

    let revoke = async || {
        revoke_client(&store.revoker, &client_id("alpha"))
            .await
            .unwrap();
        sqlx::query_scalar::<_, i64>(
            "SELECT (SELECT count(*) FROM oauth2_access_tokens WHERE NOT revoked) \
             + (SELECT count(*) FROM oauth2_refresh_tokens WHERE NOT revoked) \
             + (SELECT count(*) FROM oauth2_authorization_codes WHERE NOT revoked)",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };

    // The three credentials of the second client stay, after one run and after a repetition.
    assert_eq!(revoke().await, 3);
    assert_eq!(revoke().await, 3);
    let active: Vec<bool> =
        sqlx::query_scalar("SELECT active FROM oauth2_clients ORDER BY identifier")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(active, [false, true]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_client_that_is_not_registered_changes_nothing(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    store.clients.remove(&client_id("alpha")).await.unwrap();

    revoke_client(&store.revoker, &client_id("alpha"))
        .await
        .unwrap();

    assert_eq!(revoked(&store, "a").await, [false, false, false]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn removing_a_client_leaves_its_tokens_codes_and_refresh_tokens_valid(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;

    store.clients.remove(&client_id("alpha")).await.unwrap();

    assert!(store.access.find(&token_id("t-a")).await.unwrap().is_some());
    assert!(store.codes.find(&token_id("c-a")).await.unwrap().is_some());
    assert_eq!(
        store
            .refresh
            .find(&token_id("r-a"))
            .await
            .unwrap()
            .unwrap()
            .access_token,
        Some(token_id("t-a"))
    );
    assert_eq!(revoked(&store, "a").await, [false, false, false]);
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_tables_fails_both_revocations(pool: PgPool) {
    let revoker = PgCredentialsRevoker::new(pool);

    assert!(revoker.revoke_for_user("ann@example.com").await.is_err());
    assert!(revoke_client(&revoker, &client_id("alpha")).await.is_err());
    assert!(
        revoker
            .revoke_for_authorization_code(&token_id("c-1"))
            .await
            .is_err()
    );
    assert!(
        revoker
            .authorization_code_replayed(&token_id("c-1"))
            .await
            .is_err()
    );
}

/// The user of the first pair of the seed at the second client, with a token, a code and a
/// refresh token of their own.
async fn seed_user_at_other_client(store: &Store) {
    store
        .access
        .save(&access_token("t-c", "beta", Some("ann@example.com")))
        .await
        .unwrap();
    store
        .codes
        .save(&code("c-c", "beta", Some("ann@example.com")))
        .await
        .unwrap();
    store
        .refresh
        .save(
            &refresh_token("r-c", Some("t-c"))
                .with_owner(client_id("beta"), Some("ann@example.com".to_owned())),
        )
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_user_at_a_client_leaves_the_user_at_other_clients_and_other_users(
    pool: PgPool,
) {
    let store = store(&pool);
    seed(&store).await;
    seed_user_at_other_client(&store).await;
    orphan_refresh_tokens(&store, &pool).await;
    // The access tokens went with the orphaning; the other pair keeps the rows it needs.
    store
        .access
        .save(&access_token("t-c", "beta", Some("ann@example.com")))
        .await
        .unwrap();

    store
        .revoker
        .revoke_for_user_and_client("ann@example.com", &client_id("alpha"))
        .await
        .unwrap();

    assert!(refresh_revoked(&store, "r-a").await);
    assert!(refresh_revoked(&store, "r-none").await);
    assert!(!refresh_revoked(&store, "r-b").await);
    assert!(!refresh_revoked(&store, "r-c").await);
    assert!(
        !store
            .codes
            .find(&token_id("c-c"))
            .await
            .unwrap()
            .unwrap()
            .revoked
    );
    assert!(
        store
            .codes
            .find(&token_id("c-a"))
            .await
            .unwrap()
            .unwrap()
            .revoked
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_user_at_a_client_revokes_its_access_tokens_and_only_those(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    seed_user_at_other_client(&store).await;

    store
        .revoker
        .revoke_for_user_and_client("ann@example.com", &client_id("alpha"))
        .await
        .unwrap();

    let access = async |id: &'static str| {
        store
            .access
            .find(&token_id(id))
            .await
            .unwrap()
            .unwrap()
            .revoked
    };
    assert!(access("t-a").await);
    assert!(!access("t-b").await);
    assert!(!access("t-c").await);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_user_at_a_client_fails_when_the_database_does(pool: PgPool) {
    let store = store(&pool);
    pool.close().await;

    let result = store
        .revoker
        .revoke_for_user_and_client("ann@example.com", &client_id("alpha"))
        .await;

    assert!(result.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_generation_of_a_family_grows_with_each_revocation_of_that_family_only(pool: PgPool) {
    let store = store(&pool);
    seed(&store).await;
    let generation = |user: &'static str, client: &'static str| {
        let revoker = &store.revoker;
        async move {
            revoker
                .family_generation(user, &client_id(client))
                .await
                .unwrap()
        }
    };
    assert_eq!(generation("ann@example.com", "alpha").await, 0);

    for _ in 0..2 {
        store
            .revoker
            .revoke_for_user_and_client("ann@example.com", &client_id("alpha"))
            .await
            .unwrap();
    }
    store
        .revoker
        .revoke_for_user("bob@example.com")
        .await
        .unwrap();

    assert_eq!(generation("ann@example.com", "alpha").await, 2);
    assert_eq!(generation("ann@example.com", "beta").await, 0);
    assert_eq!(generation("bob@example.com", "beta").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reading_the_generation_of_a_family_fails_when_the_database_does(pool: PgPool) {
    let store = store(&pool);
    pool.close().await;

    let result = store
        .revoker
        .family_generation("ann@example.com", &client_id("alpha"))
        .await;

    assert!(result.is_err());
}
