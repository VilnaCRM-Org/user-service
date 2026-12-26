use std::sync::Arc;

use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::session::SessionStore as _;
use user_domain::two_factor::{
    Enabling, EnrollmentError, EventsFailed, RecoveryCode, TwoFactorEnrollment as _,
    TwoFactorStore as _,
};
use user_domain::user::{EventContext, User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PgSessionStore, PgTwoFactorEnrollment, PgTwoFactorStore, PgUserRepository,
};

use crate::sessions::{session, token};
use crate::support::{at, id, record, valkey_settings};

pub(crate) fn enrollment(pool: &PgPool) -> PgTwoFactorEnrollment {
    let valkey =
        Arc::new(shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap());
    let cache = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey);
    PgTwoFactorEnrollment::new(pool.clone(), cache)
}

fn context() -> EventContext {
    EventContext {
        event_id: id(500),
        occurred_at: at(0),
    }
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

fn codes() -> Vec<RecoveryCode> {
    (1..=8)
        .map(|n| RecoveryCode::new(format!("c{n}"), id(1).to_string(), format!("hash-{n}")))
        .collect()
}

async fn stored_user(pool: &PgPool) -> User {
    let mut record = record(1, "ann@example.com");
    record.two_factor_enabled = false;
    record.two_factor_secret = Some("sealed".to_owned());
    record.last_accepted_totp_timestep = None;
    let user = User::restore(record);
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
async fn enabling_stores_everything_and_keeps_only_the_current_session(pool: PgPool) {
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
    user.enable_two_factor(context());
    let batch = codes();
    let seen = std::sync::Mutex::new(None);

    enrollment(&pool)
        .enable(
            &Enabling {
                user: &user,
                codes: &batch,
                keep_session_id: Some("current"),
                at: at(5),
            },
            &|revoked| {
                *seen.lock().unwrap() = Some(revoked);
                Ok(vec![message("user.all_sessions_revoked")])
            },
        )
        .await
        .unwrap();

    assert_eq!(seen.lock().unwrap().unwrap().sessions, 1);
    let found = PgUserRepository::new(pool.clone())
        .find_by_id(&owner)
        .await
        .unwrap()
        .unwrap();
    assert!(found.is_two_factor_enabled());
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 8);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        1
    );
    let revoked: i64 = count(
        &pool,
        "SELECT COUNT(*) FROM auth_sessions WHERE revoked_reason = 'two_factor_enabled' AND id = 'other'",
    )
    .await;
    assert_eq!(revoked, 1);
    let kept: i64 = count(
        &pool,
        "SELECT COUNT(*) FROM auth_sessions WHERE id = 'current' AND revoked_at IS NULL",
    )
    .await;
    assert_eq!(kept, 1);
}

async fn enable_at_step(pool: &PgPool, mut user: User, step: i64) -> Option<i64> {
    user.restart_totp_watermark(step);
    user.enable_two_factor(context());
    let batch = codes();
    enrollment(pool)
        .enable(
            &Enabling {
                user: &user,
                codes: &batch,
                keep_session_id: None,
                at: at(5),
            },
            &|_revoked| Ok(vec![message("user.two_factor_enabled")]),
        )
        .await
        .unwrap();
    PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap()
        .last_accepted_totp_timestep()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn enabling_stores_the_time_step_of_the_confirm_code_so_that_it_cannot_sign_in(pool: PgPool) {
    let user = stored_user(&pool).await;

    let stored = enable_at_step(&pool, user, 33).await;

    assert_eq!(stored, Some(33));
    let store = PgTwoFactorStore::new(pool.clone());
    let owner = id(1).to_string();
    assert!(!store.advance_totp_timestep(&owner, 33).await.unwrap());
    assert!(store.advance_totp_timestep(&owner, 34).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn enabling_overwrites_a_stale_higher_watermark_of_the_old_secret(pool: PgPool) {
    let stale = {
        let mut record = record(1, "ann@example.com");
        record.two_factor_enabled = false;
        record.two_factor_secret = Some("sealed".to_owned());
        record.last_accepted_totp_timestep = Some(500);
        User::restore(record)
    };
    PgUserRepository::new(pool.clone())
        .save(&stale)
        .await
        .unwrap();

    let stored = enable_at_step(&pool, stale, 33).await;

    assert_eq!(stored, Some(33));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_event_that_cannot_be_built_stores_nothing(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    user.enable_two_factor(context());
    let batch = codes();

    let error = enrollment(&pool)
        .enable(
            &Enabling {
                user: &user,
                codes: &batch,
                keep_session_id: None,
                at: at(5),
            },
            &|_revoked| Err(EventsFailed),
        )
        .await
        .unwrap_err();

    assert_eq!(error, EnrollmentError::Events(EventsFailed));
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 0);
    let found = PgUserRepository::new(pool)
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert!(!found.is_two_factor_enabled());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn disabling_stores_the_account_deletes_the_codes_and_appends_the_events(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    let batch = codes();
    user.enable_two_factor(context());
    enrollment(&pool)
        .enable(
            &Enabling {
                user: &user,
                codes: &batch,
                keep_session_id: None,
                at: at(5),
            },
            &|_revoked| Ok(Vec::new()),
        )
        .await
        .unwrap();
    user.disable_two_factor(context());

    enrollment(&pool)
        .disable(&user, &[message("user.two_factor_disabled")])
        .await
        .unwrap();

    let found = PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert!(!found.is_two_factor_enabled());
    assert_eq!(found.two_factor_secret(), None);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 0);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failed_outbox_write_rolls_the_disabling_back(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    user.enable_two_factor(context());
    user.disable_two_factor(context());
    // PostgreSQL refuses a NUL byte in a text column.
    let broken = OutboxMessage {
        payload: "\u{0}".to_owned(),
        ..message("user.two_factor_disabled")
    };

    let error = enrollment(&pool)
        .disable(&user, &[broken])
        .await
        .unwrap_err();

    assert_eq!(error, EnrollmentError::Unavailable);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_another_account_owns_stores_nothing(pool: PgPool) {
    stored_user(&pool).await;
    let mut other = record(2, "ann@example.com");
    other.two_factor_enabled = true;
    let other = User::restore(other);

    let error = enrollment(&pool)
        .disable(&other, &[message("user.two_factor_disabled")])
        .await
        .unwrap_err();

    assert_eq!(error, EnrollmentError::Unavailable);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn two_confirmations_at_once_store_one_set_of_codes_and_refuse_the_other(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    user.enable_two_factor(context());
    let batch = codes();
    let store = enrollment(&pool);
    let enabling = Enabling {
        user: &user,
        codes: &batch,
        keep_session_id: None,
        at: at(5),
    };
    let events = |_revoked| Ok(vec![message("user.all_sessions_revoked")]);

    let outcomes: [Result<(), EnrollmentError>; 3] = tokio::join!(
        store.enable(&enabling, &events),
        store.enable(&enabling, &events),
        store.enable(&enabling, &events)
    )
    .into();

    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert!(
        outcomes
            .iter()
            .filter_map(|outcome| outcome.as_ref().err())
            .all(|error| *error == EnrollmentError::AlreadyEnabled)
    );
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 8);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_account_that_is_gone_stores_nothing(pool: PgPool) {
    let mut record = record(9, "gone@example.com");
    record.two_factor_enabled = false;
    record.two_factor_secret = Some("sealed".to_owned());
    let mut user = User::restore(record);
    user.enable_two_factor(context());
    let batch = codes();

    let error = enrollment(&pool)
        .enable(
            &Enabling {
                user: &user,
                codes: &batch,
                keep_session_id: None,
                at: at(5),
            },
            &|_revoked| Ok(Vec::new()),
        )
        .await
        .unwrap_err();

    assert_eq!(error, EnrollmentError::Unavailable);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM users").await, 0);
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_setup_replaces_the_secret_only_while_the_factor_is_off(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    let store = enrollment(&pool);
    let users = PgUserRepository::new(pool.clone());
    let owner = id(1).to_string();

    user.set_two_factor_secret(Some("fresh".to_owned()));
    store.set_up(&user).await.unwrap();
    let stored = users.find_by_id(&owner).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some("fresh"));

    sqlx::query("UPDATE users SET two_factor_enabled = TRUE")
        .execute(&pool)
        .await
        .unwrap();
    user.set_two_factor_secret(Some("late".to_owned()));
    assert_eq!(
        store.set_up(&user).await,
        Err(EnrollmentError::AlreadyEnabled)
    );
    let stored = users.find_by_id(&owner).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some("fresh"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_setup_after_the_deletion_does_not_create_the_row_again(pool: PgPool) {
    let user = stored_user(&pool).await;
    PgUserRepository::new(pool.clone())
        .delete(&user)
        .await
        .unwrap();

    let refused = enrollment(&pool).set_up(&user).await;

    assert_eq!(refused, Err(EnrollmentError::Unavailable));
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM users").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_setup_and_new_codes_are_stored_only_on_an_account_that_still_takes_them(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    let store = enrollment(&pool);

    store.set_up(&user).await.unwrap();
    assert!(matches!(
        store.replace_codes(&user, &codes()).await,
        Err(EnrollmentError::NotEnabled)
    ));

    user.enable_two_factor(context());
    sqlx::query("UPDATE users SET two_factor_enabled = TRUE")
        .execute(&pool)
        .await
        .unwrap();
    store.replace_codes(&user, &codes()).await.unwrap();
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 8);
    assert!(matches!(
        store.set_up(&user).await,
        Err(EnrollmentError::AlreadyEnabled)
    ));

    sqlx::query("UPDATE users SET password = 'another'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        store.replace_codes(&user, &[]).await,
        Err(EnrollmentError::CredentialsChanged)
    ));
    assert_eq!(count(&pool, "SELECT COUNT(*) FROM recovery_codes").await, 8);
}
