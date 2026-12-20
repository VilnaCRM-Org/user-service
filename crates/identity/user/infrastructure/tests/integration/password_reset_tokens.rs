use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::Locale;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::mail::{
    CurrencyCheck as _, CurrencyError, DeliveryKey, MailIntent, MailTemplate, TokenKind,
    TokenReference,
};
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use shared_infrastructure::valkey::ValkeyStore;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use test_support::clock::FakeClock;
use user_domain::deletion::{AccountRemoval, AccountRemover as _, UserDeletionCleanup};
use user_domain::password_reset::{
    PasswordResetIssue, PasswordResetStore as _, PasswordResetStoreError, PasswordResetToken,
};
use user_domain::user::UserRepository as _;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::password_reset_tokens::{consume, find, insert};
use user_infrastructure::persistence::{
    PasswordResetTokensCleanup, PgAccountRemover, PgPasswordResetStore, PgPasswordResetTokens,
    PgUserRepository,
};

use crate::support::{WRITERS, at, busy_pool, id, user, valkey_settings};

const LIFETIME: Duration = Duration::from_hours(1);

fn hash(character: char) -> String {
    character.to_string().repeat(64)
}

fn token(number: u128, character: char) -> PasswordResetToken {
    PasswordResetToken::issue(hash(character), id(number), at(0), LIFETIME)
}

pub(crate) fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

/// The address of the owner of the requests that `issue(number, _)` makes.
pub(crate) fn owner_email(number: u128) -> String {
    if number == 1 {
        "ann@example.com".to_owned()
    } else {
        format!("owner{number}@example.com")
    }
}

/// Stores the owners of `issue(1, _)` to `issue(3, _)`.
pub(crate) async fn seed_owners(pool: &PgPool) {
    for number in 1..=3 {
        let record = crate::support::record(number, &owner_email(number));
        sqlx::query(
            "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
             VALUES ($1, $2, $3, 'AB', 'hash', true, true) ON CONFLICT DO NOTHING",
        )
        .bind(record.id.as_uuid())
        .bind(&record.email)
        .bind(user_domain::user::normalize_email(&record.email))
        .execute(pool)
        .await
        .unwrap();
    }
}

pub(crate) fn issue(number: u128, character: char) -> PasswordResetIssue {
    let event_id = id(number
        .saturating_mul(1_000)
        .saturating_add(u128::from(character)));
    PasswordResetIssue {
        email: owner_email(number),
        token: token(number, character),
        outbox: [
            "user.password_reset_requested",
            "user.password_reset_email_sent",
        ]
        .into_iter()
        .map(|event_type| OutboxMessage {
            id: event_id,
            topic: "user.events.v1".to_owned(),
            key: id(number).to_string(),
            event_type: event_type.to_owned(),
            payload: "{}".to_owned(),
            occurred_at: at(0),
        })
        .collect(),
        mails: vec![MailIntent {
            key: DeliveryKey {
                event_id,
                event_type: "user.password_reset_email_sent".to_owned(),
                subscriber: "password_reset_email".to_owned(),
                role: "recipient".to_owned(),
            },
            recipient: "ann@example.com".to_owned(),
            locale: Locale::En,
            template: MailTemplate::PasswordReset,
            subject_key: "email.password_reset.subject".to_owned(),
            text_key: "email.password_reset.text".to_owned(),
            variables: BTreeMap::from([("token".to_owned(), "rawtoken".to_owned())]),
            token: Some(TokenReference {
                kind: TokenKind::PasswordReset,
                hash: hash(character),
            }),
        }],
    }
}

pub(crate) fn store(pool: &PgPool) -> PgPasswordResetStore {
    PgPasswordResetStore::new(pool.clone(), mail_outbox(), Arc::new(FakeClock::at(at(0))))
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "password_reset_tokens" => "SELECT COUNT(*) FROM password_reset_tokens",
        "outbox_messages" => "SELECT COUNT(*) FROM outbox_messages",
        "mail_deliveries" => "SELECT COUNT(*) FROM mail_deliveries",
        other => panic!("no count for {other}"),
    };
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

async fn stored(pool: &PgPool, token_hash: &str) -> Option<PasswordResetToken> {
    let mut connection = pool.acquire().await.unwrap();
    find(&mut connection, token_hash).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_reads_back_with_every_field(pool: PgPool) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    insert(work.connection(), &token(1, 'a')).await.unwrap();
    work.commit().await.unwrap();

    assert_eq!(stored(&pool, &hash('a')).await, Some(token(1, 'a')));
    assert_eq!(stored(&pool, &hash('b')).await, None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_writes_the_token_the_two_events_and_the_mail_together(pool: PgPool) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();

    assert_eq!(stored(&pool, &hash('a')).await, Some(token(1, 'a')));
    assert_eq!(count(&pool, "outbox_messages").await, 2);
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_raw_token_is_in_no_table_but_the_sealed_mail_payload(pool: PgPool) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();

    let plain: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM mail_deliveries WHERE payload LIKE '%rawtoken%'")
            .fetch_one(&pool)
            .await
            .unwrap();

    assert_eq!(plain, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failure_after_the_token_rolls_the_token_back(pool: PgPool) {
    let store = store(&pool);
    seed_owners(&pool).await;
    store.issue(&issue(1, 'a')).await.unwrap();

    // The same token digest again violates the primary key; the second request leaves nothing.
    seed_owners(&pool).await;
    let error = store.issue(&issue(2, 'a')).await.unwrap_err();

    assert_eq!(error, PasswordResetStoreError);
    assert_eq!(count(&pool, "password_reset_tokens").await, 1);
    assert_eq!(count(&pool, "outbox_messages").await, 2);
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_user_may_hold_several_live_tokens(pool: PgPool) {
    let store = store(&pool);

    seed_owners(&pool).await;
    store.issue(&issue(1, 'a')).await.unwrap();
    seed_owners(&pool).await;
    store.issue(&issue(1, 'b')).await.unwrap();

    assert_eq!(count(&pool, "password_reset_tokens").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_is_consumed_once_and_then_refused(pool: PgPool) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();
    let mut connection = pool.acquire().await.unwrap();

    let first = consume(&mut connection, &hash('a'), at(10)).await.unwrap();
    let second = consume(&mut connection, &hash('a'), at(11)).await.unwrap();

    assert_eq!(first, Some(id(1).to_string()));
    assert_eq!(second, None);
    assert!(stored(&pool, &hash('a')).await.unwrap().is_used);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_hash_longer_than_the_stored_one_matches_nothing_in_any_lookup(pool: PgPool) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();
    let overlong = format!("{}b", hash('a'));
    let mut connection = pool.acquire().await.unwrap();
    let live = PgPasswordResetTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));

    assert!(find(&mut connection, &overlong).await.unwrap().is_none());
    assert_eq!(
        consume(&mut connection, &overlong, at(10)).await.unwrap(),
        None
    );
    assert!(
        !live
            .is_current(&TokenReference {
                kind: TokenKind::PasswordReset,
                hash: overlong,
            })
            .await
            .unwrap()
    );
    assert!(find(&mut connection, &hash('a')).await.unwrap().is_some());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_or_expired_token_is_not_consumed_and_the_last_instant_still_counts(
    pool: PgPool,
) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();
    let mut connection = pool.acquire().await.unwrap();

    let unknown = consume(&mut connection, &hash('z'), at(10)).await.unwrap();
    let expired = consume(&mut connection, &hash('a'), at(3_601))
        .await
        .unwrap();
    let at_the_end = consume(&mut connection, &hash('a'), at(3_600))
        .await
        .unwrap();

    assert_eq!(unknown, None);
    assert_eq!(expired, None);
    assert_eq!(at_the_end, Some(id(1).to_string()));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_confirmations_of_one_token_exactly_one_wins(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let pool = pool.clone();
        tasks.spawn(async move {
            let mut connection = pool.acquire().await.unwrap();
            consume(&mut connection, &hash('a'), at(10)).await.unwrap()
        });
    }
    let winners = tasks.join_all().await.into_iter().flatten().count();

    assert_eq!(winners, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_currency_check_accepts_a_live_token_of_an_existing_user_and_refuses_the_rest(
    pool: PgPool,
) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    insert(work.connection(), &token(9, 'b')).await.unwrap();
    work.commit().await.unwrap();
    let reference = |character| TokenReference {
        kind: TokenKind::PasswordReset,
        hash: hash(character),
    };
    let live = PgPasswordResetTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    let at_the_end = PgPasswordResetTokens::new(pool.clone(), Arc::new(FakeClock::at(at(3_600))));
    let expired = PgPasswordResetTokens::new(pool.clone(), Arc::new(FakeClock::at(at(3_601))));

    assert!(live.is_current(&reference('a')).await.unwrap());
    assert!(at_the_end.is_current(&reference('a')).await.unwrap());
    assert!(!expired.is_current(&reference('a')).await.unwrap());
    assert!(!live.is_current(&reference('z')).await.unwrap());
    // The token of a user that does not exist is not current.
    assert!(!live.is_current(&reference('b')).await.unwrap());

    let mut connection = pool.acquire().await.unwrap();
    consume(&mut connection, &hash('a'), at(61)).await.unwrap();
    assert!(!live.is_current(&reference('a')).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_of_a_user_id_that_is_not_the_canonical_uuid_text_is_not_current_and_does_not_fail(
    pool: PgPool,
) {
    seed_owners(&pool).await;
    store(&pool).issue(&issue(1, 'a')).await.unwrap();
    let reference = TokenReference {
        kind: TokenKind::PasswordReset,
        hash: hash('a'),
    };
    let check = PgPasswordResetTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    assert!(check.is_current(&reference).await.unwrap());

    for user_id in [
        "not-a-uuid".to_owned(),
        String::new(),
        format!("{{{}}}", id(1)),
        id(1).to_string().replace('-', ""),
    ] {
        sqlx::query("UPDATE password_reset_tokens SET user_id = $1")
            .bind(&user_id)
            .execute(&pool)
            .await
            .unwrap();

        assert!(!check.is_current(&reference).await.unwrap(), "{user_id}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_an_account_removes_its_tokens_and_only_its_tokens(pool: PgPool) {
    let valkey = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    let users = PgUserRepository::new(pool.clone());
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&valkey);
    let remover = PgAccountRemover::new(
        pool.clone(),
        CachedUserRepository::new(Arc::new(users.clone()), port),
    );
    let owner = user(1, "ann@example.com");
    users.save(&owner).await.unwrap();
    users.save(&user(2, &owner_email(2))).await.unwrap();
    let store = store(&pool);
    seed_owners(&pool).await;
    store.issue(&issue(1, 'a')).await.unwrap();
    seed_owners(&pool).await;
    store.issue(&issue(1, 'b')).await.unwrap();
    seed_owners(&pool).await;
    store.issue(&issue(2, 'c')).await.unwrap();
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(PasswordResetTokensCleanup)];

    remover
        .remove(
            &AccountRemoval {
                user: owner,
                revoked_at: at(50),
                outbox: Vec::new(),
            },
            &cleanups,
        )
        .await
        .unwrap();

    assert_eq!(stored(&pool, &hash('a')).await, None);
    assert_eq!(stored(&pool, &hash('b')).await, None);
    assert!(stored(&pool, &hash('c')).await.is_some());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_currency_check_of_a_closed_pool_is_a_store_failure(pool: PgPool) {
    let check = PgPasswordResetTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    pool.close().await;

    let result = check
        .is_current(&TokenReference {
            kind: TokenKind::PasswordReset,
            hash: hash('a'),
        })
        .await;

    assert_eq!(result, Err(CurrencyError::Store));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_for_an_address_the_account_no_longer_has_stores_nothing(pool: PgPool) {
    seed_owners(&pool).await;
    sqlx::query("UPDATE users SET email = 'moved@example.com', normalized_email = 'moved@example.com' WHERE id = $1")
        .bind(id(1).as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let error = store(&pool).issue(&issue(1, 'a')).await.unwrap_err();

    assert_eq!(error, PasswordResetStoreError);
    assert_eq!(count(&pool, "password_reset_tokens").await, 0);
    assert_eq!(count(&pool, "outbox_messages").await, 0);
    assert_eq!(count(&pool, "mail_deliveries").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_for_an_account_that_is_gone_stores_nothing(pool: PgPool) {
    let error = store(&pool).issue(&issue(1, 'a')).await.unwrap_err();

    assert_eq!(error, PasswordResetStoreError);
    assert_eq!(count(&pool, "password_reset_tokens").await, 0);
}
