use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::Locale;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference};
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use user_domain::confirmation::{ConfirmationToken, Registration};
use user_domain::passkey::{
    Backup, ChallengeContext, PasskeyChallenge, PasskeyChallengeStore as _, PasskeyCredential,
    PasskeyPurpose, PasskeyRecord, PasskeySignUp, PasskeySignUpStore as _, PasskeySignUpStoreError,
    StartedCeremony,
};
use user_domain::session::{ClientContext, RefreshToken, Session};
use user_domain::user::{EventContext, Initials, User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PgPasskeyChallenges, PgPasskeySignUpStore, PgUserRepository, SignupMailQuota,
};

use crate::registrations::quota;
use crate::support::{at, id, valkey_settings};

const HASH: &str = "ab";

fn token_hash() -> String {
    HASH.repeat(32)
}

fn sign_up(number: u128, email: &str, credential_id: &str) -> PasskeySignUp {
    let user_id = id(number);
    let event_id = id(number.saturating_add(100));
    let context = EventContext {
        event_id,
        occurred_at: at(0),
    };
    let initials = Initials::parse("AB").unwrap();
    let mut user = User::register(user_id, email, &initials, "$2y$12$hash".to_owned(), context);
    user.mark_password_unknown();
    let session_id = format!("session-{number}");
    PasskeySignUp {
        registration: Registration {
            user,
            consent: None,
            token: ConfirmationToken::issue(token_hash(), user_id, email.to_owned(), at(0)),
            outbox: vec![OutboxMessage {
                id: event_id,
                topic: "user.events.v1".to_owned(),
                key: user_id.to_string(),
                event_type: "user.registered".to_owned(),
                payload: "{}".to_owned(),
                occurred_at: at(0),
            }],
            mails: vec![MailIntent {
                key: DeliveryKey {
                    event_id,
                    event_type: "user.registered".to_owned(),
                    subscriber: "confirmation_email".to_owned(),
                    role: "recipient".to_owned(),
                },
                recipient: email.to_owned(),
                locale: Locale::En,
                template: MailTemplate::EmailConfirmation,
                subject_key: "email.confirm.subject".to_owned(),
                text_key: "email.confirm.text".to_owned(),
                variables: BTreeMap::from([(
                    "confirmationUrl".to_owned(),
                    "https://app.example/confirm-email?token=raw".to_owned(),
                )]),
                token: Some(TokenReference {
                    kind: TokenKind::Confirmation,
                    hash: token_hash(),
                }),
            }],
        },
        credential: PasskeyCredential::register(
            format!("credential-{number}"),
            user_id.to_string(),
            PasskeyRecord {
                credential_id: credential_id.to_owned(),
                public_key: vec![1, 2, 3],
                sign_count: 0,
                transports: vec!["internal".to_owned()],
                aaguid: uuid::Uuid::nil(),
                attestation_type: "none".to_owned(),
                backup: Backup {
                    eligible: false,
                    status: false,
                },
                uv_initialized: true,
                user_handle: user_id.to_string().into_bytes(),
            },
            "",
            at(0),
        ),
        challenge_id: format!("challenge-{number}"),
        session: Session::open(
            session_id.clone(),
            user_id.to_string(),
            ClientContext {
                ip_address: "198.51.100.4".to_owned(),
                user_agent: "agent/1.0".to_owned(),
            },
            (at(0), at(900)),
            false,
        ),
        refresh_token: RefreshToken::issue(
            format!("refresh-{number}"),
            session_id,
            user_id.to_string(),
            token_hash(),
            at(3_600),
        ),
    }
}

fn store(pool: &PgPool) -> PgPasskeySignUpStore {
    limited_store(pool, quota(0, 0))
}

fn limited_store(pool: &PgPool, quota: SignupMailQuota) -> PgPasskeySignUpStore {
    let valkey =
        Arc::new(shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap());
    let cache = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey);
    let mail = MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    );
    PgPasskeySignUpStore::new(
        pool.clone(),
        cache,
        mail,
        Arc::new(FakeClock::at(at(0))),
        quota,
    )
}

async fn challenge(pool: &PgPool, id: &str) {
    let challenge = PasskeyChallenge::issue(
        id.to_owned(),
        PasskeyPurpose::SignUp,
        StartedCeremony {
            challenge: "Y2hhbGxlbmdl".to_owned(),
            options: "{}".to_owned(),
            state: "{}".to_owned(),
        },
        at(0),
        Duration::from_secs(300),
    )
    .with_context(ChallengeContext::default());
    PgPasskeyChallenges::new(pool.clone())
        .save(&challenge)
        .await
        .unwrap();
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "users" => "SELECT COUNT(*) FROM users",
        "confirmation_tokens" => "SELECT COUNT(*) FROM confirmation_tokens",
        "outbox_messages" => "SELECT COUNT(*) FROM outbox_messages",
        "mail_deliveries" => "SELECT COUNT(*) FROM mail_deliveries",
        "passkey_credentials" => "SELECT COUNT(*) FROM passkey_credentials",
        "passkey_challenges" => "SELECT COUNT(*) FROM passkey_challenges",
        "auth_sessions" => "SELECT COUNT(*) FROM auth_sessions",
        "auth_refresh_tokens" => "SELECT COUNT(*) FROM auth_refresh_tokens",
        other => panic!("no count for {other}"),
    };
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

async fn assert_counts(pool: &PgPool, expected: [i64; 8]) {
    let tables = [
        "users",
        "confirmation_tokens",
        "outbox_messages",
        "mail_deliveries",
        "passkey_credentials",
        "auth_sessions",
        "auth_refresh_tokens",
        "passkey_challenges",
    ];
    for (table, rows) in tables.into_iter().zip(expected) {
        assert_eq!(count(pool, table).await, rows, "rows of {table}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_up_writes_the_account_the_credential_and_the_session_together(pool: PgPool) {
    challenge(&pool, "challenge-1").await;

    store(&pool)
        .complete(&sign_up(1, "ann@example.com", "cred-1"))
        .await
        .unwrap();

    assert_counts(&pool, [1, 1, 1, 1, 1, 1, 1, 0]).await;
    let saved = PgUserRepository::new(pool.clone())
        .find_by_email("ann@example.com")
        .await
        .unwrap()
        .unwrap();
    assert!(!saved.record().confirmed);
    assert_eq!(saved.record().has_password, Some(false));
    let label: String = sqlx::query_scalar("SELECT label FROM passkey_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(label, "Passkey");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_taken_address_writes_nothing_and_keeps_the_challenge_row(pool: PgPool) {
    challenge(&pool, "challenge-1").await;
    challenge(&pool, "challenge-2").await;
    let store = store(&pool);
    store
        .complete(&sign_up(1, "ann@example.com", "cred-1"))
        .await
        .unwrap();

    let error = store
        .complete(&sign_up(2, "ANN@example.com", "cred-2"))
        .await
        .unwrap_err();

    assert_eq!(error, PasskeySignUpStoreError::DuplicateEmail);
    assert_counts(&pool, [1, 1, 1, 1, 1, 1, 1, 1]).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_taken_credential_writes_nothing(pool: PgPool) {
    challenge(&pool, "challenge-1").await;
    challenge(&pool, "challenge-2").await;
    let store = store(&pool);
    store
        .complete(&sign_up(1, "ann@example.com", "cred-1"))
        .await
        .unwrap();

    let error = store
        .complete(&sign_up(2, "bob@example.com", "cred-1"))
        .await
        .unwrap_err();

    assert_eq!(error, PasskeySignUpStoreError::DuplicateCredential);
    assert_counts(&pool, [1, 1, 1, 1, 1, 1, 1, 1]).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failure_after_the_account_is_written_rolls_the_account_back(pool: PgPool) {
    challenge(&pool, "challenge-1").await;
    let mut broken = sign_up(1, "ann@example.com", "cred-1");
    broken.session.id = "s".repeat(65);

    let error = store(&pool).complete(&broken).await.unwrap_err();

    assert_eq!(error, PasskeySignUpStoreError::Unavailable);
    assert_counts(&pool, [0, 0, 0, 0, 0, 0, 0, 1]).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_count_of_the_mails_that_fails_is_unavailable(pool: PgPool) {
    challenge(&pool, "challenge-1").await;
    sqlx::query("DROP TABLE signup_mail_days")
        .execute(&pool)
        .await
        .unwrap();

    let error = limited_store(&pool, quota(1, 0))
        .complete(&sign_up(1, "ann@example.com", "cred-1"))
        .await
        .unwrap_err();

    assert_eq!(error, PasskeySignUpStoreError::Unavailable);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_pool_that_cannot_connect_is_unavailable(pool: PgPool) {
    let store = store(&pool);
    pool.close().await;

    let error = store
        .complete(&sign_up(1, "ann@example.com", "cred-1"))
        .await
        .unwrap_err();

    assert_eq!(error, PasskeySignUpStoreError::Unavailable);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_account_that_the_database_refuses_is_unavailable_and_stores_nothing(pool: PgPool) {
    let too_long = format!("{}@example.com", "a".repeat(300));

    let error = store(&pool)
        .complete(&sign_up(1, &too_long, "cred-1"))
        .await
        .unwrap_err();

    assert_eq!(error, PasskeySignUpStoreError::Unavailable);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_up_over_the_daily_limit_writes_nothing(pool: PgPool) {
    challenge(&pool, "challenge-1").await;
    challenge(&pool, "challenge-2").await;
    let store = limited_store(&pool, quota(1, 0));
    store
        .complete(&sign_up(1, "ann@example.com", "cred-1"))
        .await
        .unwrap();
    let mut second = sign_up(2, "bob@example.com", "cred-2");
    second.registration.token.token_hash = "cd".repeat(32);
    second.refresh_token.token_hash = "cd".repeat(32);

    let error = store.complete(&second).await.unwrap_err();

    assert!(
        matches!(error, PasskeySignUpStoreError::MailLimit(_)),
        "{error:?}"
    );
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(users, 1);
}
