use std::sync::Arc;

use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate};
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use user_domain::email_change::{
    EmailChangeIssue, EmailChangeRequest, EmailChangeWrite, RequestedChange,
};
use user_domain::password_reset::{PasswordResetConfirmer as _, PasswordResetStore as _};
use user_domain::profile::{
    EventsFailed, OtherSessions, ProfileChange, ProfileError, ProfileStore as _,
};
use user_domain::session::SessionStore as _;
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::email_change_requests::replace_on;
use user_infrastructure::persistence::users::address_taken_on;
use user_infrastructure::persistence::{
    CredentialsRevocation, PgProfileStore, PgSessionStore, PgUserRepository, SignupMailQuota,
};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use crate::password_reset_confirmation::{confirmation, stack};
use crate::password_reset_tokens::{issue as reset_issue, owner_email, store as reset_tokens};
use crate::registrations::quota;
use crate::sessions::{session, token};
use crate::support::{RecordingRevoker, at, busy_pool, id, record, valkey_settings};

fn store(pool: &PgPool) -> PgProfileStore {
    limited_store(pool, quota(0, 0))
}

fn limited_store(pool: &PgPool, quota: SignupMailQuota) -> PgProfileStore {
    let valkey =
        Arc::new(shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap());
    let cache = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey);
    PgProfileStore::new(
        pool.clone(),
        cache,
        mail_outbox(),
        Arc::new(FakeClock::at(at(0))),
        quota,
    )
}

fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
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
                checked: None,
                user: &user,
                revoke_others: Some(OtherSessions {
                    keep_session_id: Some("current"),
                    at: at(5),
                }),
                email_change: EmailChangeWrite::Withdraw,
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
async fn a_password_change_deletes_the_pending_second_steps_of_the_user_only(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    for (step, owner) in [("mine", id(1).to_string()), ("theirs", id(2).to_string())] {
        sqlx::query(
            "INSERT INTO pending_two_factor (id, user_id, created_at, expires_at) \
             VALUES ($1, $2, now(), now() + interval '1 hour')",
        )
        .bind(step)
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
    }
    user.set_password_hash("$2y$12$new".to_owned());

    store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: Some(OtherSessions {
                    keep_session_id: None,
                    at: at(5),
                }),
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_revoked| Ok(vec![message("user.all_sessions_revoked")]),
        )
        .await
        .unwrap();

    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM pending_two_factor WHERE id = 'mine'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM pending_two_factor WHERE id = 'theirs'"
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
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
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
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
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
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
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
                checked: None,
                user: &other,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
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

fn intent(role: &str, recipient: &str) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: id(700),
            event_type: "email.change_requested".to_owned(),
            subscriber: "email_change_requested".to_owned(),
            role: role.to_owned(),
        },
        recipient: recipient.to_owned(),
        locale: shared_domain::Locale::En,
        template: MailTemplate::Notice,
        subject_key: "email_change.confirm.subject".to_owned(),
        text_key: "email_change.confirm.text".to_owned(),
        variables: std::collections::BTreeMap::new(),
        token: None,
    }
}

fn issue(confirm: char, cancel: char, new_email: &str) -> EmailChangeIssue {
    EmailChangeIssue {
        request: EmailChangeRequest::issue(
            RequestedChange {
                confirmation_token_hash: confirm.to_string().repeat(64),
                cancellation_token_hash: cancel.to_string().repeat(64),
                user_id: id(1),
                old_email: "ann@example.com".to_owned(),
                new_email: new_email.to_owned(),
            },
            at(0),
        ),
        mails: vec![
            intent("new-address", new_email),
            intent("old-address", "ann@example.com"),
        ],
    }
}

async fn request_of(pool: &PgPool) -> Option<(String, String, i64)> {
    sqlx::query_as::<_, (String, String, i64)>(
        "SELECT confirmation_token_hash, new_email, request_seq FROM email_change_requests",
    )
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn replace(pool: &PgPool, issue: &EmailChangeIssue) {
    let mut user = stored_user_ref(pool).await;
    user.update("new@example.com", None, None, crate::support::context(1));
    store(pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Replace(issue),
            },
            &|_revoked| Ok(vec![message("email.change_requested")]),
        )
        .await
        .unwrap();
}

async fn stored_user_ref(pool: &PgPool) -> User {
    PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_new_address_stores_the_request_with_the_bumped_counter_and_queues_both_mails(
    pool: PgPool,
) {
    stored_user(&pool).await;

    replace(&pool, &issue('a', 'b', "new@example.com")).await;

    let (confirm, new_email, sequence) = request_of(&pool).await.unwrap();
    assert_eq!(confirm, "a".repeat(64));
    assert_eq!(new_email, "new@example.com");
    assert_eq!(sequence, 1);
    assert_eq!(count(&pool, "SELECT email_change_seq FROM users").await, 1);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        2
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM mail_deliveries WHERE record_key IS NULL"
        )
        .await,
        0,
        "the mails of an e-mail change carry the key of the user"
    );
    let found = stored_user_ref(&pool).await;
    assert_eq!(found.pending_email(), Some("new@example.com"));
    assert_eq!(found.email(), "ann@example.com");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_newer_request_replaces_the_older_one_and_numbers_it_higher(pool: PgPool) {
    stored_user(&pool).await;
    replace(&pool, &issue('a', 'b', "new@example.com")).await;

    replace(&pool, &issue('c', 'd', "newer@example.com")).await;

    let (confirm, new_email, sequence) = request_of(&pool).await.unwrap();
    assert_eq!(confirm, "c".repeat(64));
    assert_eq!(new_email, "newer@example.com");
    assert_eq!(sequence, 2);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_older_request_never_replaces_a_newer_one(pool: PgPool) {
    stored_user(&pool).await;
    let mut connection = pool.acquire().await.unwrap();
    let newer = EmailChangeRequest {
        sequence: 5,
        ..issue('c', 'd', "newer@example.com").request
    };
    let older = EmailChangeRequest {
        sequence: 4,
        ..issue('a', 'b', "new@example.com").request
    };

    let stored_newer = replace_on(&mut connection, &newer).await.unwrap();
    let stored_older = replace_on(&mut connection, &older).await.unwrap();

    assert!(stored_newer);
    assert!(!stored_older);
    let (confirm, _new_email, sequence) = request_of(&pool).await.unwrap();
    assert_eq!(confirm, "c".repeat(64));
    assert_eq!(sequence, 5);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_older_request_queues_no_mail(pool: PgPool) {
    stored_user(&pool).await;
    sqlx::query("UPDATE users SET email_change_seq = 9")
        .execute(&pool)
        .await
        .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    let newer = EmailChangeRequest {
        sequence: 50,
        ..issue('c', 'd', "newer@example.com").request
    };
    replace_on(&mut connection, &newer).await.unwrap();

    replace(&pool, &issue('a', 'b', "new@example.com")).await;

    // The counter is 10 and the stored request has 50: the new one is skipped and writes no mail.
    let (confirm, _new_email, _sequence) = request_of(&pool).await.unwrap();
    assert_eq!(confirm, "c".repeat(64));
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn resubmitting_the_current_address_withdraws_the_request(pool: PgPool) {
    stored_user(&pool).await;
    replace(&pool, &issue('a', 'b', "new@example.com")).await;
    let user = stored_user_ref(&pool).await;

    store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await
        .unwrap();

    assert!(request_of(&pool).await.is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_change_that_keeps_the_request_leaves_the_pending_address_alone(pool: PgPool) {
    stored_user(&pool).await;
    replace(&pool, &issue('a', 'b', "new@example.com")).await;
    let user = stored_user_ref(&pool).await;

    store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Keep,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await
        .unwrap();

    let (confirm, new_email, _sequence) = request_of(&pool).await.unwrap();
    assert_eq!(
        (confirm, new_email),
        ("a".repeat(64), "new@example.com".to_owned())
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failed_event_leaves_no_request_behind(pool: PgPool) {
    stored_user(&pool).await;
    let mut user = stored_user_ref(&pool).await;
    user.update("new@example.com", None, None, crate::support::context(1));
    let new_request = issue('a', 'b', "new@example.com");

    let error = store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Replace(&new_request),
            },
            &|_revoked| Err(EventsFailed),
        )
        .await
        .unwrap_err();

    assert_eq!(error, ProfileError::Events(EventsFailed));
    assert!(request_of(&pool).await.is_none());
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_table_that_fails_stores_nothing(pool: PgPool) {
    stored_user(&pool).await;
    crate::support::drop_table(&pool, "email_change_requests").await;
    let mut user = stored_user_ref(&pool).await;
    user.update("new@example.com", None, None, crate::support::context(1));
    let issue = issue('a', 'b', "new@example.com");

    let error = store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Replace(&issue),
            },
            &|_revoked| Ok(vec![message("email.change_requested")]),
        )
        .await
        .unwrap_err();

    assert_eq!(error, ProfileError::Unavailable);
    assert_eq!(stored_user_ref(&pool).await.email(), "ann@example.com");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_is_taken_by_another_user_but_not_by_its_own_owner(pool: PgPool) {
    let user = stored_user(&pool).await;
    let mut connection = pool.acquire().await.unwrap();

    let taken = address_taken_on(&mut connection, user.normalized_email(), id(2))
        .await
        .unwrap();
    let own = address_taken_on(&mut connection, user.normalized_email(), id(1))
        .await
        .unwrap();
    let unknown = address_taken_on(&mut connection, "nobody@example.com", id(2))
        .await
        .unwrap();

    assert_eq!((taken, own, unknown), (true, false, false));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_spends_the_outstanding_reset_tokens_of_the_account_only(pool: PgPool) {
    let mut user = stored_user(&pool).await;
    crate::password_reset_tokens::seed_owners(&pool).await;
    let resets = crate::password_reset_tokens::store(&pool);
    resets
        .issue(&crate::password_reset_tokens::issue(1, 'a'))
        .await
        .unwrap();
    resets
        .issue(&crate::password_reset_tokens::issue(2, 'b'))
        .await
        .unwrap();
    user.set_password_hash("$2y$12$new".to_owned());

    store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: Some(OtherSessions {
                    keep_session_id: None,
                    at: at(5),
                }),
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await
        .unwrap();

    let used: Vec<(String, bool)> =
        sqlx::query_as("SELECT user_id, is_used FROM password_reset_tokens ORDER BY user_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        used,
        [(id(1).to_string(), true), (id(2).to_string(), false)]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_update_that_keeps_the_password_leaves_the_reset_tokens(pool: PgPool) {
    let user = stored_user(&pool).await;
    crate::password_reset_tokens::store(&pool)
        .issue(&crate::password_reset_tokens::issue(1, 'a'))
        .await
        .unwrap();

    store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await
        .unwrap();

    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM password_reset_tokens WHERE is_used = FALSE"
        )
        .await,
        1
    );
}

async fn change_password(
    pool: &PgPool,
    revoker: Arc<RecordingRevoker>,
    revoke_others: bool,
) -> Result<(), ProfileError> {
    let mut user = stored_user(pool).await;
    user.set_password_hash("$2y$12$new".to_owned());
    store(pool)
        .with_credentials_revocation(CredentialsRevocation::through(revoker))
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: revoke_others.then_some(OtherSessions {
                    keep_session_id: None,
                    at: at(5),
                }),
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_| Ok(vec![message("user.updated")]),
        )
        .await
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_asks_for_the_credentials_of_the_address_and_another_update_does_not(
    pool: PgPool,
) {
    let changed = RecordingRevoker::new();
    let unchanged = RecordingRevoker::new();

    change_password(&pool, Arc::clone(&changed), true)
        .await
        .unwrap();
    change_password(&pool, Arc::clone(&unchanged), false)
        .await
        .unwrap();

    assert_eq!(changed.seen(), ["ann@example.com"]);
    assert_eq!(unchanged.seen(), Vec::<String>::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_revoker_that_fails_rolls_the_password_change_back(pool: PgPool) {
    let error = change_password(&pool, RecordingRevoker::failing(), true)
        .await
        .unwrap_err();

    assert!(matches!(error, ProfileError::Unavailable));
    let found = PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.password_hash(), "$2y$12$hash");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        0
    );
}

/// The profile update used to write every column of the copy that the command read before it. A
/// password that a reset committed in between was written back to the old hash.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_profile_update_does_not_write_back_the_password_of_a_stale_copy(pool: PgPool) {
    let copy = stored_user(&pool).await;
    sqlx::query(
        "UPDATE users SET password = '$2y$12$reset', two_factor_enabled = FALSE WHERE id = $1",
    )
    .bind(id(1).as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &copy,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await
        .unwrap();

    let row: (String, bool) =
        sqlx::query_as("SELECT password, two_factor_enabled FROM users WHERE id = $1")
            .bind(id(1).as_uuid())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(row, ("$2y$12$reset".to_owned(), false));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_update_that_rests_on_a_check_needs_the_address_and_the_password_to_be_unchanged(
    pool: PgPool,
) {
    let user = stored_user(&pool).await;
    let other_address = User::restore(record(1, "other@example.com"));
    let mut other_password = User::restore(record(1, "ann@example.com"));
    other_password.set_password_hash("$2y$12$other".to_owned());
    let store = store(&pool);

    for (read, unchanged) in [
        (&user, true),
        (&other_address, false),
        (&other_password, false),
    ] {
        let result = store
            .store(
                &ProfileChange {
                    checked: Some(read),
                    user: &user,
                    revoke_others: None,
                    email_change: EmailChangeWrite::Withdraw,
                },
                &|_revoked| Ok(Vec::new()),
            )
            .await;

        if unchanged {
            assert!(result.is_ok(), "{result:?}");
        } else {
            assert!(
                matches!(result, Err(ProfileError::CredentialsChanged)),
                "{result:?}"
            );
        }
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_profile_update_of_a_user_that_is_gone_is_a_store_failure(pool: PgPool) {
    let copy = User::restore(record(1, "ann@example.com"));

    let result = store(&pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &copy,
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_revoked| Ok(vec![message("user.updated")]),
        )
        .await;

    assert!(matches!(result, Err(ProfileError::Unavailable)));
}

/// A reset confirmation took the token row and then the user row, and a password change took the
/// user row and then spent the reset tokens: two opposite orders, which PostgreSQL ends with a
/// deadlock error. Both take the user row first now.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_reset_confirmation_racing_a_password_change_of_the_same_user_never_deadlocks(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const ROUNDS: u8 = 15;
    let pool = busy_pool(options, connect).await;
    let (confirmer, profiles) = (stack(&pool).confirmer, store(&pool));
    for round in 0..ROUNDS {
        let number = 100 + u128::from(round);
        let character = char::from(b'a'.saturating_add(round));
        let owner = User::restore(record(number, &owner_email(number)));
        PgUserRepository::new(pool.clone())
            .save(&owner)
            .await
            .unwrap();
        reset_tokens(&pool)
            .issue(&reset_issue(number, character))
            .await
            .unwrap();
        let mut reset = confirmation(
            User::restore(record(number, &owner_email(number))),
            character,
            10,
        );
        reset.mails[0].key.event_id = id(10_000 + u128::from(round));
        for message in &mut reset.outbox {
            message.id = id(20_000 + u128::from(round));
        }
        let mut changed = owner;
        changed.set_password_hash("$2y$12$profile".to_owned());

        let change = ProfileChange {
            checked: None,
            user: &changed,
            revoke_others: Some(OtherSessions {
                keep_session_id: None,
                at: at(5),
            }),
            email_change: EmailChangeWrite::Withdraw,
        };
        let events = |_revoked| Ok(vec![message("user.all_sessions_revoked")]);
        let (confirmed, updated) = tokio::join!(
            confirmer.confirm(&reset, &[]),
            profiles.store(&change, &events)
        );

        assert!(
            !matches!(
                confirmed,
                Err(user_domain::password_reset::ConfirmationError::Unavailable)
            ),
            "round {round}: the confirmation failed (deadlock?): {confirmed:?}"
        );
        assert!(
            updated.is_ok(),
            "round {round}: the update failed (deadlock?): {updated:?}"
        );
    }
}

/// Asks for the change of the address of the stored account within `quota`.
async fn change_address(pool: &PgPool, quota: SignupMailQuota) -> Result<(), ProfileError> {
    let mut user = stored_user_ref(pool).await;
    user.update("new@example.com", None, None, crate::support::context(1));
    let issue = issue('a', 'b', "new@example.com");
    limited_store(pool, quota)
        .store(
            &ProfileChange {
                checked: None,
                user: &user,
                revoke_others: None,
                email_change: EmailChangeWrite::Replace(&issue),
            },
            &|_revoked| Ok(vec![message("email.change_requested")]),
        )
        .await
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_change_over_a_mail_limit_stores_nothing(pool: PgPool) {
    stored_user(&pool).await;

    let error = change_address(&pool, quota(2, 0)).await.unwrap_err();

    assert!(matches!(error, ProfileError::MailLimit(_)), "{error:?}");
    assert!(request_of(&pool).await.is_none());
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_change_reserves_its_three_mails_and_counts_for_the_new_address(pool: PgPool) {
    stored_user(&pool).await;

    change_address(&pool, quota(3, 1)).await.unwrap();

    assert_eq!(
        count(&pool, "SELECT SUM(ordered) FROM signup_mail_days").await,
        3
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM signup_mail_recipients").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_mail_count_that_fails_stores_no_address_change(pool: PgPool) {
    stored_user(&pool).await;
    crate::support::drop_table(&pool, "signup_mail_days").await;

    let error = change_address(&pool, quota(3, 0)).await.unwrap_err();

    assert_eq!(error, ProfileError::Unavailable);
    assert!(request_of(&pool).await.is_none());
}
