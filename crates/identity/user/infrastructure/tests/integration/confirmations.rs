use std::collections::BTreeMap;
use std::sync::Arc;

use shared_domain::port::mail::{
    CurrencyCheck as _, DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference,
};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Locale, Uuid};
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use user_domain::confirmation::{
    ConfirmationStore as _, ConfirmationToken, Consumption, MailedWriteError, Registration,
    RegistrationStore as _, Replacement,
};
use user_domain::user::{EventContext, Initials, User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PgConfirmationStore, PgConfirmationTokens, PgRegistrationStore, PgUserRepository,
    SignupMailQuota,
};

use crate::registrations::quota;
use crate::support::{at, drop_table, id, valkey_settings};

fn digest(letter: &str) -> String {
    letter.repeat(64)
}

fn cache(pool: &PgPool) -> CachedUserRepository {
    let valkey =
        Arc::new(shared_infrastructure::valkey::ValkeyStore::new(valkey_settings()).unwrap());
    CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey)
}

fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

fn store(pool: &PgPool, seconds: u64) -> PgConfirmationStore {
    limited_store(pool, seconds, quota(0, 0))
}

fn limited_store(pool: &PgPool, seconds: u64, quota: SignupMailQuota) -> PgConfirmationStore {
    PgConfirmationStore::new(
        pool.clone(),
        cache(pool),
        mail_outbox(),
        Arc::new(FakeClock::at(at(seconds))),
        quota,
    )
}

async fn register(pool: &PgPool, number: u128, email: &str, hash: &str) -> User {
    let user_id = id(number);
    let context = EventContext {
        event_id: id(number.saturating_add(100)),
        occurred_at: at(0),
    };
    let initials = Initials::parse("AB").unwrap();
    let user = User::register(user_id, email, &initials, "$2y$12$hash".to_owned(), context);
    let registration = Registration {
        user,
        consent: None,
        token: ConfirmationToken::issue(hash.to_owned(), user_id, email.to_owned(), at(0)),
        outbox: Vec::new(),
        mails: Vec::new(),
    };
    let registrations = PgRegistrationStore::new(
        pool.clone(),
        cache(pool),
        mail_outbox(),
        Arc::new(FakeClock::at(at(0))),
        quota(0, 0),
    );
    registrations.register(&registration).await.unwrap();
    PgUserRepository::new(pool.clone())
        .find_by_id(&user_id.to_string())
        .await
        .unwrap()
        .unwrap()
}

fn message(user_id: Uuid, kind: &str) -> OutboxMessage {
    OutboxMessage {
        id: id(900),
        topic: "user.events.v1".to_owned(),
        key: user_id.to_string(),
        event_type: kind.to_owned(),
        payload: "{}".to_owned(),
        occurred_at: at(0),
    }
}

fn consumption(mut user: User, hash: &str, now: u64) -> Consumption {
    user.confirm(
        hash,
        EventContext {
            event_id: id(900),
            occurred_at: at(now),
        },
    );
    let user_id = user.id();
    Consumption {
        user,
        token_hash: hash.to_owned(),
        outbox: vec![message(user_id, "user.confirmed")],
        now: at(now),
    }
}

fn mail(user_id: Uuid, hash: &str) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: id(901),
            event_type: "confirmation_email.send".to_owned(),
            subscriber: "confirmation_email".to_owned(),
            role: "recipient".to_owned(),
        },
        recipient: format!("{user_id}@example.com"),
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
            hash: hash.to_owned(),
        }),
    }
}

fn replacement(
    previous: Option<ConfirmationToken>,
    user_id: Uuid,
    hash: &str,
    now: u64,
) -> Replacement {
    let next = ConfirmationToken::issue(
        hash.to_owned(),
        user_id,
        "ann@example.com".to_owned(),
        at(now),
    );
    Replacement {
        previous,
        next,
        mails: vec![mail(user_id, hash)],
    }
}

async fn count(pool: &PgPool, query: &'static str) -> i64 {
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_is_found_by_its_digest_and_by_its_user(pool: PgPool) {
    register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);

    let by_hash = store.find_by_hash(&digest("a")).await.unwrap().unwrap();
    let by_user = store.find_by_user(id(1)).await.unwrap().unwrap();

    assert_eq!(by_hash, by_user);
    assert_eq!(by_hash.times_sent, 1);
    assert_eq!(by_hash.email, "ann@example.com");
    assert_eq!(by_hash.expires_at, at(24 * 3_600));
    assert!(store.find_by_hash(&digest("b")).await.unwrap().is_none());
    assert!(store.find_by_user(id(2)).await.unwrap().is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_confirms_the_account_deletes_the_token_and_writes_the_event(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);

    let confirmed = store
        .consume(&consumption(user, &digest("a"), 60))
        .await
        .unwrap();

    assert!(confirmed);
    let saved = PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert!(saved.record().confirmed);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM confirmation_tokens").await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM outbox_messages WHERE event_type = 'user.confirmed'"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_keeps_what_another_request_wrote_after_the_user_was_read(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    sqlx::query("UPDATE users SET password = 'changed-hash', initials = 'ZZ' WHERE id = $1")
        .bind(id(1).as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let confirmed = store(&pool, 60)
        .consume(&consumption(user, &digest("a"), 60))
        .await
        .unwrap();

    assert!(confirmed);
    let saved = PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert!(saved.record().confirmed);
    assert_eq!(saved.record().password_hash, "changed-hash");
    assert_eq!(saved.record().initials, "ZZ");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_works_once(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);
    assert!(
        store
            .consume(&consumption(user, &digest("a"), 60))
            .await
            .unwrap()
    );
    let again = PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();

    let second = store
        .consume(&consumption(again, &digest("a"), 61))
        .await
        .unwrap();

    assert!(!second);
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM outbox_messages WHERE event_type = 'user.confirmed'"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_token_confirms_nobody_and_writes_nothing(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 24 * 3_600 + 1);

    let confirmed = store
        .consume(&consumption(user, &digest("a"), 24 * 3_600 + 1))
        .await
        .unwrap();

    assert!(!confirmed);
    let saved = PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap();
    assert!(!saved.record().confirmed);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM confirmation_tokens").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_issued_for_an_address_the_account_left_confirms_nobody(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    sqlx::query("UPDATE users SET email = 'new@example.com' WHERE id = $1")
        .bind(id(1).as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let store = store(&pool, 60);

    let confirmed = store
        .consume(&consumption(user, &digest("a"), 60))
        .await
        .unwrap();

    assert!(!confirmed);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM confirmation_tokens").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_whose_user_id_is_not_a_canonical_uuid_matches_nobody_and_raises_no_error(
    pool: PgPool,
) {
    for user_id in ["not-a-uuid", "", "8BE90127-9840-4235-A6DA-39B8DEBFB223"] {
        sqlx::query("DELETE FROM confirmation_tokens")
            .execute(&pool)
            .await
            .unwrap();
        let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
        sqlx::query("UPDATE confirmation_tokens SET user_id = $1")
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
        let store = store(&pool, 60);

        let confirmed = store
            .consume(&consumption(user, &digest("a"), 60))
            .await
            .unwrap();

        assert!(!confirmed, "{user_id}");
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM confirmation_tokens").await,
            1,
            "{user_id}: the token stays"
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
            0,
            "{user_id}: no event is written"
        );
        sqlx::query("DELETE FROM users")
            .execute(&pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn racing_confirmations_confirm_once(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = Arc::new(store(&pool, 60));
    let mut tasks = Vec::new();
    for _ in 0..crate::support::WRITERS {
        let store = Arc::clone(&store);
        let attempt = consumption(
            PgUserRepository::new(pool.clone())
                .find_by_id(&user.id().to_string())
                .await
                .unwrap()
                .unwrap(),
            &digest("a"),
            60,
        );
        tasks.push(tokio::spawn(async move {
            store.consume(&attempt).await.unwrap()
        }));
    }

    let mut results = Vec::new();
    for task in tasks {
        results.push(task.await.unwrap());
    }
    let winners = results.iter().filter(|won| **won).count();

    assert_eq!(winners, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_hash_longer_than_the_stored_one_matches_nothing_in_any_lookup(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);
    // 65 characters: `::char(64)` would truncate the last one and match the stored digest.
    let overlong = format!("{}b", digest("a"));
    let live = PgConfirmationTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    let previous =
        ConfirmationToken::issue(overlong.clone(), id(1), "ann@example.com".to_owned(), at(0));

    assert!(store.find_by_hash(&overlong).await.unwrap().is_none());
    assert!(
        !store
            .consume(&consumption(user, &overlong, 60))
            .await
            .unwrap()
    );
    assert!(
        !store
            .replace(&replacement(Some(previous), id(1), &digest("c"), 60))
            .await
            .unwrap()
    );
    assert!(
        !live
            .is_current(&TokenReference {
                kind: TokenKind::Confirmation,
                hash: overlong,
            })
            .await
            .unwrap()
    );
    assert!(store.find_by_hash(&digest("a")).await.unwrap().is_some());
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_resend_replaces_the_token_and_writes_the_mail_together(pool: PgPool) {
    register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 120);
    let previous = store.find_by_user(id(1)).await.unwrap();

    let replaced = store
        .replace(&replacement(previous, id(1), &digest("b"), 120))
        .await
        .unwrap();

    assert!(replaced);
    assert!(store.find_by_hash(&digest("a")).await.unwrap().is_none());
    assert!(store.find_by_hash(&digest("b")).await.unwrap().is_some());
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        1
    );
    let old = PgConfirmationTokens::new(pool.clone(), Arc::new(FakeClock::at(at(121))));
    let reference = |hash: String| TokenReference {
        kind: TokenKind::Confirmation,
        hash,
    };
    assert!(!old.is_current(&reference(digest("a"))).await.unwrap());
    assert!(old.is_current(&reference(digest("b"))).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_resend_that_lost_the_race_writes_nothing(pool: PgPool) {
    register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 120);
    let previous = store.find_by_user(id(1)).await.unwrap();
    assert!(
        store
            .replace(&replacement(previous.clone(), id(1), &digest("b"), 120))
            .await
            .unwrap()
    );

    let replaced = store
        .replace(&replacement(previous, id(1), &digest("c"), 121))
        .await
        .unwrap();

    assert!(!replaced);
    assert!(store.find_by_hash(&digest("c")).await.unwrap().is_none());
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_first_token_is_inserted_and_a_second_first_token_loses(pool: PgPool) {
    let store = store(&pool, 120);

    let first = store
        .replace(&replacement(None, id(5), &digest("d"), 120))
        .await
        .unwrap();
    let second = store
        .replace(&replacement(None, id(5), &digest("e"), 121))
        .await
        .unwrap();

    assert!(first);
    assert!(!second);
    let kept = store.find_by_user(id(5)).await.unwrap().unwrap();
    assert_eq!(kept.token_hash, digest("d"));
    assert_eq!(kept.allowed_to_send_after, at(180));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_database_that_fails_is_reported_as_unavailable(pool: PgPool) {
    let store = store(&pool, 60);
    let initials = Initials::parse("AB").unwrap();
    let context = EventContext {
        event_id: id(100),
        occurred_at: at(0),
    };
    let user = User::register(
        id(1),
        "ann@example.com",
        &initials,
        "hash".to_owned(),
        context,
    );
    pool.close().await;

    assert!(store.find_by_hash(&digest("a")).await.is_err());
    assert!(store.find_by_user(id(1)).await.is_err());
    assert!(
        store
            .replace(&replacement(None, id(1), &digest("a"), 60))
            .await
            .is_err()
    );
    assert!(
        store
            .consume(&consumption(user, &digest("a"), 60))
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_whose_token_table_fails_is_unavailable(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);
    drop_table(&pool, "confirmation_tokens").await;

    assert!(
        store
            .consume(&consumption(user, &digest("a"), 60))
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_whose_outbox_fails_is_unavailable(pool: PgPool) {
    let user = register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);
    drop_table(&pool, "outbox_messages").await;

    assert!(
        store
            .consume(&consumption(user, &digest("a"), 60))
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_resend_whose_token_table_fails_is_unavailable(pool: PgPool) {
    register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);
    let previous = store.find_by_hash(&digest("a")).await.unwrap();
    drop_table(&pool, "confirmation_tokens").await;

    assert!(
        store
            .replace(&replacement(previous, id(1), &digest("b"), 60))
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_resend_whose_mail_table_fails_is_unavailable(pool: PgPool) {
    register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = store(&pool, 60);
    let previous = store.find_by_hash(&digest("a")).await.unwrap();
    drop_table(&pool, "mail_deliveries").await;

    assert!(
        store
            .replace(&replacement(previous, id(1), &digest("b"), 60))
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_resend_over_the_daily_limit_keeps_the_token_and_writes_no_mail(pool: PgPool) {
    register(&pool, 1, "ann@example.com", &digest("a")).await;
    let store = limited_store(&pool, 60, quota(1, 0));
    let first = store.find_by_hash(&digest("a")).await.unwrap();
    assert!(
        store
            .replace(&replacement(first, id(1), &digest("b"), 60))
            .await
            .unwrap()
    );
    let second = store.find_by_hash(&digest("b")).await.unwrap();

    let refused = store
        .replace(&replacement(second, id(1), &digest("c"), 60))
        .await;

    assert!(
        matches!(refused, Err(MailedWriteError::Limit(_))),
        "{refused:?}"
    );
    assert!(store.find_by_hash(&digest("b")).await.unwrap().is_some());
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        1
    );
}
