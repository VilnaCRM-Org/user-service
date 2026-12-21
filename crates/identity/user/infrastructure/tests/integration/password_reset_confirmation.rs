use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{BoxError, Locale};
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::valkey::ValkeyStore;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Row as _};
use user_domain::email_change::{EmailChangeRequest, RequestedChange};
use user_domain::password_reset::{
    ConfirmationError, CredentialResetHook, PasswordResetConfirmation, PasswordResetConfirmer as _,
    PasswordResetStore as _, ResetTransaction, TokenRefusal,
};
use user_domain::session::{PendingTwoFactor, SessionStore as _};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::cache::keys::{email_key, id_key};
use user_infrastructure::persistence::email_change_requests::replace_on;
use user_infrastructure::persistence::{
    PgPasswordResetConfirmer, PgResetTransaction, PgSessionStore, PgUserRepository,
};

use crate::password_reset_tokens::{issue, mail_outbox, store};
use crate::sessions::{session, token};
use crate::support::{WRITERS, at, busy_pool, id, user, valkey_settings};

const EMAIL: &str = "ann@example.com";

fn hash(character: char) -> String {
    character.to_string().repeat(64)
}

pub(crate) struct Stack {
    store: Arc<ValkeyStore>,
    pub(crate) confirmer: PgPasswordResetConfirmer,
}

pub(crate) fn stack(pool: &PgPool) -> Stack {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    let cached = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), port);
    Stack {
        store,
        confirmer: PgPasswordResetConfirmer::new(pool.clone(), mail_outbox(), cached),
    }
}

fn outbox_message(number: u128, event_type: &str) -> OutboxMessage {
    OutboxMessage {
        id: id(number),
        topic: "user.events.v1".to_owned(),
        key: id(1).to_string(),
        event_type: event_type.to_owned(),
        payload: "{}".to_owned(),
        occurred_at: at(5),
    }
}

pub(crate) fn confirmation(
    owner: User,
    character: char,
    now_seconds: u64,
) -> PasswordResetConfirmation {
    let mut owner = owner;
    owner.set_password_hash("$2y$12$newhash".to_owned());
    PasswordResetConfirmation {
        token_hash: hash(character),
        user: owner,
        now: at(now_seconds),
        revocation: Arc::new(|count| {
            Ok(OutboxMessage {
                payload: format!("{{\"revokedCount\":{count}}}"),
                ..outbox_message(900, "user.all_sessions_revoked")
            })
        }),
        outbox: vec![
            outbox_message(901, "user.password_reset_confirmed"),
            outbox_message(901, "user.updated"),
        ],
        mails: vec![MailIntent {
            key: DeliveryKey {
                event_id: id(901),
                event_type: "user.password_reset_confirmed".to_owned(),
                subscriber: "password_reset_confirmed_email".to_owned(),
                role: "recipient".to_owned(),
            },
            recipient: EMAIL.to_owned(),
            locale: Locale::En,
            template: MailTemplate::Notice,
            subject_key: "email.password.reset.confirmed.subject".to_owned(),
            text_key: "email.password.reset.confirmed.text".to_owned(),
            variables: std::collections::BTreeMap::new(),
            token: None,
        }],
    }
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let statement = match table {
        "marker" => "SELECT count(*) AS n FROM marker",
        "outbox_messages" => "SELECT count(*) AS n FROM outbox_messages",
        "mail_deliveries" => "SELECT count(*) AS n FROM mail_deliveries",
        other => panic!("no counter for {other}"),
    };
    sqlx::query(statement)
        .fetch_one(pool)
        .await
        .unwrap()
        .get("n")
}

/// A user with a session and a refresh token, and a reset token of the digest `a`.
pub(crate) async fn populated(pool: &PgPool) -> User {
    let owner = user(1, EMAIL);
    PgUserRepository::new(pool.clone())
        .save(&owner)
        .await
        .unwrap();
    let sessions = PgSessionStore::new(pool.clone());
    sessions
        .insert_session(&session("s1", &id(1).to_string()))
        .await
        .unwrap();
    sessions
        .insert_refresh_token(&token("t1", "s1", &id(1).to_string(), 'a'))
        .await
        .unwrap();
    store(pool).issue(&issue(1, 'a')).await.unwrap();
    sqlx::query("DELETE FROM outbox_messages")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM mail_deliveries")
        .execute(pool)
        .await
        .unwrap();
    owner
}

async fn password_of(pool: &PgPool) -> (String, Option<bool>) {
    let row = sqlx::query("SELECT password, has_password FROM users WHERE id = $1")
        .bind(id(1).as_uuid())
        .fetch_one(pool)
        .await
        .unwrap();
    (row.get("password"), row.get("has_password"))
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_consumes_the_token_replaces_the_password_and_revokes_the_sessions(
    pool: PgPool,
) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;

    let revoked = stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap();

    assert_eq!(revoked, 1);
    assert_eq!(
        password_of(&pool).await,
        ("$2y$12$newhash".to_owned(), Some(true))
    );
    let stored = stack.confirmer.find(&hash('a')).await.unwrap().unwrap();
    assert!(stored.is_used);
    let sessions = PgSessionStore::new(pool.clone());
    let ended = sessions.find_session("s1", at(20)).await.unwrap().unwrap();
    assert_eq!(ended.revoked_at, Some(at(10)));
    let row =
        sqlx::query("SELECT revoked_at, revoked_reason FROM auth_refresh_tokens WHERE id = 't1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        row.get::<Option<String>, _>("revoked_reason").as_deref(),
        Some("password_reset")
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn confirming_one_token_spends_every_other_outstanding_token_of_the_user(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    crate::password_reset_tokens::seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'b')).await.unwrap();
    crate::password_reset_tokens::seed_owners(&pool).await;
    store(&pool).issue(&issue(2, 'c')).await.unwrap();

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap();

    assert!(
        stack
            .confirmer
            .find(&hash('b'))
            .await
            .unwrap()
            .unwrap()
            .is_used
    );
    assert!(
        !stack
            .confirmer
            .find(&hash('c'))
            .await
            .unwrap()
            .unwrap()
            .is_used,
        "the token of another user stays"
    );
    let error = stack
        .confirmer
        .confirm(&confirmation(user(1, EMAIL), 'b', 11), &[])
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ConfirmationError::Refused(TokenRefusal::AlreadyUsed)
    ));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_withdraws_the_pending_email_change(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    sqlx::query("UPDATE users SET pending_email = 'new@example.com' WHERE id = $1")
        .bind(id(1).as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let request = EmailChangeRequest::issue(
        RequestedChange {
            confirmation_token_hash: hash('x'),
            cancellation_token_hash: hash('y'),
            user_id: id(1),
            old_email: EMAIL.to_owned(),
            new_email: "new@example.com".to_owned(),
        },
        at(0),
    );
    let mut connection = pool.acquire().await.unwrap();
    assert!(replace_on(&mut connection, &request).await.unwrap());
    drop(connection);

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap();

    let pending: Option<String> = sqlx::query_scalar("SELECT pending_email FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, None);
    let requests: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM email_change_requests")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(requests, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_ends_the_pending_second_steps_of_the_user_only(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    let sessions = PgSessionStore::new(pool.clone());
    for (step, user_id) in [("p1", id(1).to_string()), ("p2", "someone-else".to_owned())] {
        sessions
            .save_pending_two_factor(&PendingTwoFactor::begin(
                step.to_owned(),
                user_id,
                at(1_000),
            ))
            .await
            .unwrap();
    }

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap();

    let left: Vec<String> = sqlx::query_scalar("SELECT id FROM pending_two_factor")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, ["p2"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_events_and_the_notice_mail_are_written_with_the_revocation_first(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap();

    let types: Vec<String> =
        sqlx::query_scalar("SELECT event_type FROM outbox_messages ORDER BY position")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        types,
        [
            "user.all_sessions_revoked",
            "user.password_reset_confirmed",
            "user.updated"
        ]
    );
    let revoked: String = sqlx::query_scalar(
        "SELECT payload FROM outbox_messages WHERE event_type = 'user.all_sessions_revoked'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(revoked, "{\"revokedCount\":1}");
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_cache_keys_of_the_user_are_forgotten_after_the_commit(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    for key in [id_key(id(1)), email_key(EMAIL)] {
        stack
            .store
            .set(&key, "cached", Duration::from_secs(60))
            .await
            .unwrap();
    }

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap();

    assert!(stack.store.get(&id_key(id(1))).await.unwrap().is_none());
    assert!(stack.store.get(&email_key(EMAIL)).await.unwrap().is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_token_is_refused_and_nothing_changes(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;

    let error = stack
        .confirmer
        .confirm(&confirmation(owner, 'z', 10), &[])
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        ConfirmationError::Refused(TokenRefusal::NotFound)
    ));
    assert_eq!(password_of(&pool).await.0, "$2y$12$hash");
    assert_eq!(count(&pool, "outbox_messages").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_token_is_refused_as_expired(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;

    let error = stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 3_601), &[])
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        ConfirmationError::Refused(TokenRefusal::Expired)
    ));
    assert_eq!(password_of(&pool).await.0, "$2y$12$hash");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_that_ends_this_second_still_works(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 3_600), &[])
        .await
        .unwrap();

    assert_eq!(password_of(&pool).await.0, "$2y$12$newhash");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_used_token_is_refused_and_a_second_confirmation_changes_nothing(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    stack
        .confirmer
        .confirm(&confirmation(user(1, EMAIL), 'a', 10), &[])
        .await
        .unwrap();

    let error = stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 20), &[])
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        ConfirmationError::Refused(TokenRefusal::AlreadyUsed)
    ));
    assert_eq!(count(&pool, "outbox_messages").await, 3);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_user_that_is_gone_rolls_the_consumption_back(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id(1).as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let error = stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await
        .unwrap_err();

    assert!(matches!(error, ConfirmationError::UserGone));
    let stored = stack.confirmer.find(&hash('a')).await.unwrap().unwrap();
    assert!(!stored.is_used);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM users")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

#[derive(Debug)]
struct Marking {
    fail: bool,
}

#[async_trait]
impl CredentialResetHook for Marking {
    async fn reset(
        &self,
        transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let postgres = PgResetTransaction::of(transaction).ok_or("not a PostgreSQL transaction")?;
        sqlx::query("INSERT INTO marker (user_id) VALUES ($1)")
            .bind(user.id().to_string())
            .execute(postgres.connection())
            .await?;
        if self.fail {
            Err("hook failed".into())
        } else {
            Ok(())
        }
    }
}

async fn with_marker_table(pool: &PgPool) {
    sqlx::query("CREATE TABLE marker (user_id TEXT NOT NULL)")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registered_hook_runs_in_the_transaction_of_the_confirmation(pool: PgPool) {
    let stack = stack(&pool);
    with_marker_table(&pool).await;
    let owner = populated(&pool).await;
    let hooks: Vec<Arc<dyn CredentialResetHook>> = vec![Arc::new(Marking { fail: false })];

    stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &hooks)
        .await
        .unwrap();

    assert_eq!(count(&pool, "marker").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_hook_rolls_the_whole_confirmation_back(pool: PgPool) {
    let stack = stack(&pool);
    with_marker_table(&pool).await;
    let owner = populated(&pool).await;
    let hooks: Vec<Arc<dyn CredentialResetHook>> = vec![Arc::new(Marking { fail: true })];

    let error = stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &hooks)
        .await
        .unwrap_err();

    assert!(matches!(error, ConfirmationError::Hook(_)));
    assert_eq!(count(&pool, "marker").await, 0);
    assert_eq!(count(&pool, "outbox_messages").await, 0);
    assert_eq!(password_of(&pool).await.0, "$2y$12$hash");
    let stored = stack.confirmer.find(&hash('a')).await.unwrap().unwrap();
    assert!(!stored.is_used);
    let session = PgSessionStore::new(pool.clone())
        .find_session("s1", at(20))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(session.revoked_at, None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_outbox_write_rolls_the_confirmation_back(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    let mut broken = confirmation(owner, 'a', 10);
    broken.outbox = vec![OutboxMessage {
        topic: "a\0b".to_owned(),
        ..outbox_message(901, "user.updated")
    }];

    let error = stack.confirmer.confirm(&broken, &[]).await.unwrap_err();

    assert!(matches!(error, ConfirmationError::Unavailable));
    assert_eq!(password_of(&pool).await.0, "$2y$12$hash");
    let stored = stack.confirmer.find(&hash('a')).await.unwrap().unwrap();
    assert!(!stored.is_used);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_revocation_message_rolls_the_confirmation_back(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    let mut broken = confirmation(owner, 'a', 10);
    broken.revocation = Arc::new(|_count| Err("cannot build".into()));

    let error = stack.confirmer.confirm(&broken, &[]).await.unwrap_err();

    assert!(matches!(error, ConfirmationError::Hook(_)));
    assert_eq!(password_of(&pool).await.0, "$2y$12$hash");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_mail_that_cannot_be_stored_rolls_the_confirmation_back(pool: PgPool) {
    let stack = stack(&pool);
    let owner = populated(&pool).await;
    let mut broken = confirmation(owner, 'a', 10);
    broken.mails[0].key.subscriber = "s".repeat(1_000_000);
    let confirmer = PgPasswordResetConfirmer::new(
        pool.clone(),
        MailOutbox::new(
            Arc::new(PayloadCipher::new("integration-key")),
            "example.com",
        ),
        CachedUserRepository::new(
            Arc::new(PgUserRepository::new(pool.clone())),
            Arc::<ValkeyStore>::clone(&stack.store),
        ),
    );

    let error = confirmer.confirm(&broken, &[]).await.unwrap_err();

    assert!(matches!(error, ConfirmationError::Unavailable));
    assert_eq!(password_of(&pool).await.0, "$2y$12$hash");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_confirmations_of_one_token_exactly_one_applies(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    let stack = stack(&pool);
    populated(&pool).await;

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let confirmer = stack.confirmer.clone();
        let attempt = confirmation(user(1, EMAIL), 'a', 10);
        tasks.spawn(async move { confirmer.confirm(&attempt, &[]).await });
    }
    let outcomes = tasks.join_all().await;

    let winners = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
    assert_eq!(winners, 1);
    for outcome in outcomes.into_iter().filter_map(Result::err) {
        assert!(matches!(
            outcome,
            ConfirmationError::Refused(TokenRefusal::AlreadyUsed)
        ));
    }
    assert_eq!(count(&pool, "outbox_messages").await, 3);
}

#[test]
fn a_transaction_of_another_adapter_is_not_a_postgres_transaction() {
    struct Foreign;
    impl ResetTransaction for Foreign {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    assert!(PgResetTransaction::of(&mut Foreign).is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_store(pool: PgPool) {
    let stack = stack(&pool);
    let owner = user(1, EMAIL);
    pool.close().await;

    let confirmed = stack
        .confirmer
        .confirm(&confirmation(owner, 'a', 10), &[])
        .await;
    let found = stack.confirmer.find(&hash('a')).await;

    assert!(matches!(confirmed, Err(ConfirmationError::Unavailable)));
    assert!(matches!(found, Err(ConfirmationError::Unavailable)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_table_that_fails_is_an_unavailable_store(pool: PgPool) {
    let stack = stack(&pool);
    crate::support::drop_table(&pool, "password_reset_tokens").await;

    let found = stack.confirmer.find(&hash('a')).await;

    assert!(matches!(found, Err(ConfirmationError::Unavailable)));
}
