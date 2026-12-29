use std::collections::BTreeMap;
use std::sync::Arc;

use shared_domain::Locale;
use shared_domain::port::mail::{
    CurrencyCheck as _, CurrencyError, DeliveryKey, MailIntent, MailTemplate, TokenKind,
    TokenReference,
};
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use user_domain::confirmation::{
    ConfirmationToken, MailedWriteError, Registration, RegistrationStore as _,
};
use user_domain::user::{
    EventContext, Initials, PrivacyConsent, User, UserRepository as _, UserRepositoryError,
};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PgConfirmationTokens, PgRegistrationStore, PgUserRepository, SignupMailLimits, SignupMailQuota,
};

use crate::support::{at, id, valkey_settings};

const HASH: &str = "ab";

fn token_hash() -> String {
    HASH.repeat(32)
}

pub(crate) fn registration(number: u128, email: &str) -> Registration {
    let user_id = id(number);
    let event_id = id(number.saturating_add(100));
    let context = EventContext {
        event_id,
        occurred_at: at(0),
    };
    let initials = Initials::parse("AB").unwrap();
    let user = User::register(user_id, email, &initials, "$2y$12$hash".to_owned(), context);
    Registration {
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
    }
}

pub(crate) fn cache(pool: &PgPool) -> CachedUserRepository {
    let valkey =
        Arc::new(shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap());
    CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey)
}

pub(crate) fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

/// The quota of `everyone` and `recipient` mails a day; 0 is no limit.
pub(crate) fn quota(everyone: u32, recipient: u32) -> SignupMailQuota {
    SignupMailQuota::new(
        SignupMailLimits {
            everyone,
            recipient,
        },
        "integration-key",
    )
}

pub(crate) fn store(pool: &PgPool) -> PgRegistrationStore {
    limited_store(pool, quota(0, 0), 0)
}

/// A store within `quota` whose clock stands `seconds` after the start of the tests.
pub(crate) fn limited_store(
    pool: &PgPool,
    quota: SignupMailQuota,
    seconds: u64,
) -> PgRegistrationStore {
    PgRegistrationStore::new(
        pool.clone(),
        cache(pool),
        mail_outbox(),
        Arc::new(FakeClock::at(at(seconds))),
        quota,
    )
}

pub(crate) async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "users" => "SELECT COUNT(*) FROM users",
        "confirmation_tokens" => "SELECT COUNT(*) FROM confirmation_tokens",
        "outbox_messages" => "SELECT COUNT(*) FROM outbox_messages",
        "mail_deliveries" => "SELECT COUNT(*) FROM mail_deliveries",
        other => panic!("no count for {other}"),
    };
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registration_writes_the_account_the_token_the_event_and_the_mail_together(pool: PgPool) {
    store(&pool)
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();

    let saved = PgUserRepository::new(pool.clone())
        .find_by_email("ann@example.com")
        .await
        .unwrap()
        .unwrap();
    assert!(!saved.record().confirmed);
    let (stored_hash, sent, user_id): (String, i32, String) =
        sqlx::query_as("SELECT token_hash, times_sent, user_id FROM confirmation_tokens")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_hash, token_hash());
    assert_eq!(sent, 1);
    assert_eq!(user_id, id(1).to_string());
    assert_eq!(count(&pool, "outbox_messages").await, 1);
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registration_forgets_the_cache_keys_of_the_new_account(pool: PgPool) {
    use shared_domain::port::kv::KeyValueStore as _;
    use user_infrastructure::cache::keys::{email_key, id_key};

    let valkey = shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap();
    let keys = [id_key(id(77)), email_key("forget@example.com")];
    for key in &keys {
        valkey
            .set(key, "stale", std::time::Duration::from_mins(1))
            .await
            .unwrap();
    }

    store(&pool)
        .register(&registration(77, "forget@example.com"))
        .await
        .unwrap();

    for key in &keys {
        assert_eq!(
            valkey.get(key).await.unwrap(),
            None,
            "{key} is still cached"
        );
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_raw_token_is_in_no_table_but_the_sealed_mail_payload(pool: PgPool) {
    store(&pool)
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();

    let plain: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM mail_deliveries WHERE payload LIKE '%token=raw%'")
            .fetch_one(&pool)
            .await
            .unwrap();

    assert_eq!(plain, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_duplicate_address_writes_nothing_and_is_reported_as_one(pool: PgPool) {
    let store = store(&pool);
    store
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();

    let error = store
        .register(&registration(2, "ann@example.com"))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            MailedWriteError::Store(UserRepositoryError::DuplicateEmail { .. })
        ),
        "{error:?}"
    );
    assert_eq!(count(&pool, "users").await, 1);
    assert_eq!(count(&pool, "confirmation_tokens").await, 1);
    assert_eq!(count(&pool, "outbox_messages").await, 1);
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failure_after_the_account_rolls_the_account_back(pool: PgPool) {
    let store = store(&pool);
    store
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();
    // The same token digest for another user violates the primary key after the account is saved.
    let error = store
        .register(&registration(2, "bob@example.com"))
        .await
        .unwrap_err();

    assert_eq!(error, UserRepositoryError::Unavailable.into());
    assert_eq!(count(&pool, "users").await, 1);
    assert_eq!(count(&pool, "outbox_messages").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_currency_check_accepts_a_live_token_and_refuses_an_expired_or_unknown_one(
    pool: PgPool,
) {
    store(&pool)
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();
    let reference = TokenReference {
        kind: TokenKind::Confirmation,
        hash: token_hash(),
    };
    let unknown = TokenReference {
        kind: TokenKind::Confirmation,
        hash: "cd".repeat(32),
    };
    let live = PgConfirmationTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    let expired = PgConfirmationTokens::new(pool, Arc::new(FakeClock::at(at(24 * 3_600 + 1))));

    assert!(live.is_current(&reference).await.unwrap());
    assert!(!live.is_current(&unknown).await.unwrap());
    assert!(!expired.is_current(&reference).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_of_a_user_id_that_is_not_the_canonical_uuid_text_is_not_current_and_does_not_fail(
    pool: PgPool,
) {
    store(&pool)
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();
    let reference = TokenReference {
        kind: TokenKind::Confirmation,
        hash: token_hash(),
    };
    let check = PgConfirmationTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    assert!(check.is_current(&reference).await.unwrap());

    for user_id in [
        "not-a-uuid".to_owned(),
        String::new(),
        format!("{{{}}}", id(1)),
        id(1).to_string().replace('-', ""),
    ] {
        sqlx::query("UPDATE confirmation_tokens SET user_id = $1")
            .bind(&user_id)
            .execute(&pool)
            .await
            .unwrap();

        assert!(!check.is_current(&reference).await.unwrap(), "{user_id}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_currency_check_fails_when_the_store_does(pool: PgPool) {
    let reference = TokenReference {
        kind: TokenKind::Confirmation,
        hash: token_hash(),
    };
    let check = PgConfirmationTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    pool.close().await;

    assert_eq!(
        check.is_current(&reference).await,
        Err(CurrencyError::Store)
    );
}

async fn consents(pool: &PgPool) -> Vec<(Option<String>, Option<i64>)> {
    sqlx::query_as(
        "SELECT privacy_version, EXTRACT(EPOCH FROM privacy_accepted_at)::bigint FROM users ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_consent_is_kept_with_the_account_and_goes_with_it(pool: PgPool) {
    let mut accepted = registration(1, "ann@example.com");
    accepted.consent = Some(PrivacyConsent {
        version: "2026-12-01".to_owned(),
        accepted_at: at(5),
    });
    store(&pool).register(&accepted).await.unwrap();
    let moment = i64::try_from(
        at(5)
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    let expected = vec![(Some("2026-12-01".to_owned()), Some(moment))];
    assert_eq!(consents(&pool).await, expected);

    let users = PgUserRepository::new(pool.clone());
    let saved = users
        .find_by_email("ann@example.com")
        .await
        .unwrap()
        .unwrap();
    users.save(&saved).await.unwrap();
    assert_eq!(consents(&pool).await, expected);

    sqlx::query("DELETE FROM users")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(consents(&pool).await, Vec::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_account_without_a_consent_has_none_recorded(pool: PgPool) {
    store(&pool)
        .register(&registration(1, "ann@example.com"))
        .await
        .unwrap();

    assert_eq!(consents(&pool).await, vec![(None, None)]);
}
