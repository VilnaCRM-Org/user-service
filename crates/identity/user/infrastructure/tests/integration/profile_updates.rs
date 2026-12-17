use std::sync::Arc;

use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::profile::{
    EventsFailed, OtherSessions, ProfileChange, ProfileError, ProfileStore as _,
};
use user_domain::session::SessionStore as _;
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{PgProfileStore, PgSessionStore, PgUserRepository};

use crate::sessions::{session, token};
use crate::support::{at, id, record, valkey_settings};

fn store(pool: &PgPool) -> PgProfileStore {
    let valkey =
        Arc::new(shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap());
    let cache = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey);
    PgProfileStore::new(pool.clone(), cache)
}

fn message(event_type: &str) -> OutboxMessage {
    OutboxMessage {
        id: id(500),
        topic: "user.events.v1".to_owned(),
        key: id(1).to_string(),
        event_type: event_type.to_owned(),
        payload: "{}".to_owned(),
        occurred_at: at(0),
    }
}

async fn stored_user(pool: &PgPool) -> User {
    let user = User::restore(record(1, "ann@example.com"));
    PgUserRepository::new(pool.clone())
        .save(&user)
        .await
        .unwrap();
    user
}

async fn count(pool: &PgPool, query: &'static str) -> i64 {
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_stores_the_account_and_revokes_the_other_sessions(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    let sessions = PgSessionStore::new(pool.clone());
    let owner = id(1).to_string();
    for name in ["current", "other"] {
        sessions
            .insert_session(&session(name, &owner))
            .await
            .unwrap();
    }
    sessions
        .insert_refresh_token(&token("t-other", "other", &owner, 'a'))
        .await
        .unwrap();
    user.set_password_hash("$2y$12$new".to_owned());
    let seen = std::sync::Mutex::new(None);

    store(&pool)
        .store(
            &ProfileChange {
                user: &user,
                revoke_others: Some(OtherSessions {
                    keep_session_id: Some("current"),
                    at: at(5),
                }),
            },
            &|revoked| {
                *seen.lock().unwrap() = Some(revoked);
                Ok(vec![message("user.all_sessions_revoked")])
            },
        )
        .await
        .unwrap();

    let revoked = seen.lock().unwrap().unwrap();
    assert_eq!((revoked.sessions, revoked.refresh_tokens), (1, 1));
    let found = PgUserRepository::new(pool.clone())
        .find_by_id(&owner)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.password_hash(), "$2y$12$new");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM auth_sessions WHERE revoked_reason = 'password_change' AND id = 'other'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM auth_sessions WHERE id = 'current' AND revoked_at IS NULL"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_update_without_a_password_change_leaves_every_session(pool: PgPool) {
    let user = stored_user(&pool).await;
    let owner = id(1).to_string();
    PgSessionStore::new(pool.clone())
        .insert_session(&session("other", &owner))
        .await
        .unwrap();
    let seen = std::sync::Mutex::new(None);

    store(&pool)
        .store(
            &ProfileChange {
                user: &user,
                revoke_others: None,
            },
            &|revoked| {
                *seen.lock().unwrap() = Some(revoked);
                Ok(vec![message("user.updated")])
            },
        )
        .await
        .unwrap();

    assert_eq!(seen.lock().unwrap().unwrap().sessions, 0);
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM auth_sessions WHERE revoked_at IS NULL"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_event_that_cannot_be_built_stores_nothing(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    user.set_password_hash("$2y$12$new".to_owned());

    let error = store(&pool)
        .store(
            &ProfileChange {
                user: &user,
                revoke_others: None,
            },
            &|_revoked| Err(EventsFailed),
        )
        .await
        .unwrap_err();

    assert_eq!(error, ProfileError::Events(EventsFailed));
    let found = PgUserRepository::new(pool)
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.password_hash(), "$2y$12$hash");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failed_outbox_write_rolls_the_update_back(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    user.set_password_hash("$2y$12$new".to_owned());
    // PostgreSQL refuses a NUL byte in a text column.
    let broken = OutboxMessage {
        payload: "\u{0}".to_owned(),
        ..message("user.updated")
    };

    let error = store(&pool)
        .store(
            &ProfileChange {
                user: &user,
                revoke_others: None,
            },
            &|_revoked| Ok(vec![broken.clone()]),
        )
        .await
        .unwrap_err();

    assert_eq!(error, ProfileError::Unavailable);
    let found = PgUserRepository::new(pool)
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.password_hash(), "$2y$12$hash");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_another_account_owns_stores_nothing(pool: PgPool) {
    stored_user(&pool).await;
    let other = User::restore(record(2, "ann@example.com"));

    let error = store(&pool)
        .store(
            &ProfileChange {
                user: &other,
                revoke_others: None,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await
        .unwrap_err();

    assert_eq!(error, ProfileError::Unavailable);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        0
    );
}
