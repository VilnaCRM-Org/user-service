use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use shared_domain::Clock;
use shared_domain::i18n::Locale;
use shared_domain::port::mail::{
    DeliveryKey, FailureReason, LeaseTerms, MailDeliveryStore as _, MailIntent, MailTemplate,
    TokenKind, TokenReference,
};
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher, PgMailDeliveryStore};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use test_support::clock::FakeClock;

const LEASE: Duration = Duration::from_secs(60);
/// Just past the lease.
const PAST_LEASE: Duration = Duration::from_secs(61);
const TERMS: LeaseTerms = LeaseTerms {
    lease: LEASE,
    max_attempts: 3,
};

fn intent(number: u128, role: &str, token: bool) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: Uuid::from_uuid(uuid::Uuid::from_u128(number)),
            event_type: "UserRegistered".to_owned(),
            subscriber: "confirmation".to_owned(),
            role: role.to_owned(),
        },
        recipient: format!("user{number}@example.com"),
        locale: Locale::En,
        template: MailTemplate::EmailConfirmation,
        subject_key: "email.confirm.subject".to_owned(),
        text_key: "email.confirm.text".to_owned(),
        variables: BTreeMap::from([(
            "confirmationUrl".to_owned(),
            "https://app.example/confirm-email?token=SECRET-RAW-TOKEN".to_owned(),
        )]),
        token: token.then(|| TokenReference {
            kind: TokenKind::Confirmation,
            hash: format!("{number:064x}"),
        }),
    }
}

fn cipher() -> Arc<PayloadCipher> {
    Arc::new(PayloadCipher::new("integration-test-key"))
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::at(
        UNIX_EPOCH
            .checked_add(Duration::from_hours(498_514))
            .unwrap(),
    ))
}

fn store(pool: &PgPool, clock: &Arc<FakeClock>) -> PgMailDeliveryStore {
    let clock: Arc<dyn Clock> = Arc::<FakeClock>::clone(clock);
    PgMailDeliveryStore::new(pool.clone(), clock, cipher())
}

async fn write(pool: &PgPool, clock: &FakeClock, intents: &[MailIntent]) {
    let mut work = UnitOfWork::begin(pool).await.unwrap();
    MailOutbox::new(cipher(), "example.com")
        .append(work.connection(), intents, "user-1", clock.now())
        .await
        .unwrap();
    work.commit().await.unwrap();
}

async fn status_of(pool: &PgPool, number: u128) -> (String, Option<String>) {
    sqlx::query_as("SELECT status, failure_reason FROM mail_deliveries WHERE event_id = $1")
        .bind(uuid::Uuid::from_u128(number))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_intent_is_one_row_with_an_encrypted_payload_and_no_raw_token_in_the_clear(
    pool: PgPool,
) {
    let clock = clock();

    write(
        &pool,
        &clock,
        &[intent(1, "primary", true), intent(1, "primary", true)],
    )
    .await;

    let (payload, hash): (String, Option<String>) =
        sqlx::query_as("SELECT payload, token_hash FROM mail_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_deliveries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
    assert!(payload.starts_with(&format!("{}:", cipher().key_id())));
    assert!(!payload.contains("SECRET-RAW-TOKEN"));
    assert_eq!(hash.as_deref(), Some(format!("{:064x}", 1).as_str()));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_row_carries_the_record_key_of_the_caller_with_or_without_an_outbox_row(
    pool: PgPool,
) {
    let clock = clock();
    // No outbox row exists for event 1 (a resent confirmation), and the one of event 2 is written
    // after the intent (the order of an e-mail change before it was fixed).
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    MailOutbox::new(cipher(), "example.com")
        .append(
            work.connection(),
            &[intent(1, "primary", false), intent(2, "primary", false)],
            "user-42",
            clock.now(),
        )
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         VALUES ($1, 'user.events.v1', 'user-42', 'UserRegistered', '{}', now())",
    )
    .bind(uuid::Uuid::from_u128(2))
    .execute(work.connection())
    .await
    .unwrap();
    work.commit().await.unwrap();

    let keys: Vec<Option<String>> =
        sqlx::query_scalar("SELECT record_key FROM mail_deliveries ORDER BY event_id")
            .fetch_all(&pool)
            .await
            .unwrap();

    assert_eq!(keys, vec![Some("user-42".to_owned()); 2]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn two_roles_of_one_event_are_two_rows_and_a_rollback_writes_none(pool: PgPool) {
    let clock = clock();
    write(
        &pool,
        &clock,
        &[
            intent(1, "new-address", true),
            intent(1, "old-address", true),
        ],
    )
    .await;
    let mut dropped = UnitOfWork::begin(&pool).await.unwrap();
    MailOutbox::new(cipher(), "example.com")
        .append(
            dropped.connection(),
            &[intent(2, "primary", false)],
            "user-1",
            clock.now(),
        )
        .await
        .unwrap();
    dropped.rollback().await.unwrap();

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_deliveries")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(rows, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claim_is_exclusive_until_its_lease_runs_out_and_the_stale_holder_is_fenced_out(
    pool: PgPool,
) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(1, "primary", true)]).await;

    let stale = store.claim(TERMS).await.unwrap().unwrap();
    let while_leased = store.claim(TERMS).await.unwrap();
    clock.advance(PAST_LEASE);
    let takeover = store.claim(TERMS).await.unwrap().unwrap();

    assert_eq!(stale.fence, 1);
    assert_eq!(stale.attempts, 1);
    assert_eq!(stale.intent.recipient, "user1@example.com");
    assert_eq!(stale.intent.token, intent(1, "primary", true).token);
    assert!(while_leased.is_none());
    assert_eq!((takeover.fence, takeover.attempts), (2, 2));
    assert!(!store.renew(&stale, LEASE).await.unwrap());
    assert!(!store.mark_sent(&stale).await.unwrap());
    assert!(store.mark_sent(&takeover).await.unwrap());
    assert_eq!(status_of(&pool, 1).await.0, "sent");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_delivery_that_is_tried_again_keeps_its_language(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    let ukrainian = MailIntent {
        locale: Locale::Uk,
        ..intent(1, "primary", true)
    };
    write(&pool, &clock, &[ukrainian]).await;

    let first = store.claim(TERMS).await.unwrap().unwrap();
    clock.advance(PAST_LEASE);
    let second = store.claim(TERMS).await.unwrap().unwrap();

    assert_eq!((first.attempts, second.attempts), (1, 2));
    assert_eq!(first.intent.locale, Locale::Uk);
    assert_eq!(second.intent, first.intent);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claim_carries_the_token_of_its_row_and_none_for_a_notice(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(2, "notice", false)]).await;

    let notice = store.claim(TERMS).await.unwrap().unwrap();

    assert_eq!(notice.intent.token, None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_delivery_whose_last_attempt_lease_ran_out_is_failed_lease_expired(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(1, "primary", true)]).await;
    for _attempt in 0..TERMS.max_attempts {
        assert!(store.claim(TERMS).await.unwrap().is_some());
        clock.advance(PAST_LEASE);
    }

    assert!(store.claim(TERMS).await.unwrap().is_none());

    assert_eq!(
        status_of(&pool, 1).await,
        (
            "failed".to_owned(),
            Some(FailureReason::LeaseExpired.name().to_owned())
        )
    );
    let payload: String = sqlx::query_scalar("SELECT payload FROM mail_deliveries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(payload, "", "a settled delivery keeps no sealed payload");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_lease_sweep_runs_once_per_interval_and_an_exhausted_row_is_never_claimed_again(
    pool: PgPool,
) {
    const SHORT: LeaseTerms = LeaseTerms {
        lease: Duration::from_secs(5),
        max_attempts: 1,
    };
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(1, "primary", true)]).await;
    assert!(store.claim(SHORT).await.unwrap().is_some());

    // Six seconds on: the lease ran out, the sweep of this interval is spent, and the row, which
    // has no attempt left, is not handed out again either.
    clock.advance(Duration::from_secs(6));
    assert!(store.claim(SHORT).await.unwrap().is_none());
    assert_eq!(status_of(&pool, 1).await.0, "pending");

    // Eleven seconds after the sweep the next claim sweeps and fails the row.
    clock.advance(Duration::from_secs(5));
    assert!(store.claim(SHORT).await.unwrap().is_none());
    assert_eq!(
        status_of(&pool, 1).await,
        (
            "failed".to_owned(),
            Some(FailureReason::LeaseExpired.name().to_owned())
        )
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_intents_of_several_records_are_written_in_one_call_with_their_own_record_keys(
    pool: PgPool,
) {
    let clock = clock();
    let first = [intent(1, "primary", true), intent(2, "primary", false)];
    let second = [intent(3, "primary", true)];
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    let outbox = MailOutbox::new(cipher(), "example.com");

    outbox
        .append_for_records(work.connection(), &[], clock.now())
        .await
        .unwrap();
    outbox
        .append_for_records(
            work.connection(),
            &[("user-1", &first), ("user-2", &second), ("user-3", &[])],
            clock.now(),
        )
        .await
        .unwrap();
    // The same intents again change nothing.
    outbox
        .append_for_records(work.connection(), &[("user-9", &second)], clock.now())
        .await
        .unwrap();
    work.commit().await.unwrap();

    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT record_key, message_id, token_kind FROM mail_deliveries ORDER BY event_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].0, "user-1");
    assert_eq!(rows[1].0, "user-1");
    assert_eq!(rows[2].0, "user-2");
    assert_eq!(rows[0].2.as_deref(), Some("confirmation"));
    assert_eq!(rows[1].2, None);
    assert!(rows.iter().all(|row| row.1.contains("@example.com")));
    let payload: String = sqlx::query_scalar("SELECT payload FROM mail_deliveries LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!payload.contains("SECRET-RAW-TOKEN"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_released_delivery_waits_for_its_delay_and_counts_a_recipient_refusal(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(1, "primary", true)]).await;
    let claim = store.claim(TERMS).await.unwrap().unwrap();

    assert!(
        store
            .release(&claim, Duration::from_secs(30), true)
            .await
            .unwrap()
    );
    let early = store.claim(TERMS).await.unwrap();
    clock.advance(Duration::from_secs(31));
    let again = store.claim(TERMS).await.unwrap().unwrap();

    assert!(early.is_none());
    assert_eq!((again.attempts, again.rcpt_failures), (2, 1));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_outcome_is_recorded_against_the_claim(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(
        &pool,
        &clock,
        &[
            intent(1, "a", true),
            intent(2, "a", true),
            intent(3, "a", true),
        ],
    )
    .await;

    let skipped = store.claim(TERMS).await.unwrap().unwrap();
    let failed = store.claim(TERMS).await.unwrap().unwrap();
    let sent = store.claim(TERMS).await.unwrap().unwrap();
    assert!(store.mark_skipped(&skipped).await.unwrap());
    assert!(
        store
            .mark_failed(&failed, FailureReason::PermanentRejection)
            .await
            .unwrap()
    );
    assert!(store.mark_sent(&sent).await.unwrap());

    assert_eq!(status_of(&pool, 1).await.0, "skipped");
    assert_eq!(
        status_of(&pool, 2).await,
        ("failed".to_owned(), Some("permanent_rejection".to_owned()))
    );
    assert_eq!(status_of(&pool, 3).await.0, "sent");
    assert!(store.claim(TERMS).await.unwrap().is_none());
    let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_deliveries WHERE payload <> ''")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 0, "a settled delivery keeps no sealed payload");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_store_that_cannot_reach_its_database_fails_every_operation(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(60, "primary", true)]).await;
    let claim = store.claim(TERMS).await.unwrap().unwrap();
    pool.close().await;

    assert!(store.claim(TERMS).await.is_err());
    assert!(store.renew(&claim, LEASE).await.is_err());
    assert!(store.mark_sent(&claim).await.is_err());
    assert!(store.mark_skipped(&claim).await.is_err());
    assert!(
        store
            .mark_failed(&claim, FailureReason::LeaseExpired)
            .await
            .is_err()
    );
    assert!(store.release(&claim, LEASE, false).await.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_payload_that_cannot_be_opened_or_read_is_a_store_error_and_not_a_mail(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(61, "primary", true)]).await;
    sqlx::query("UPDATE mail_deliveries SET payload = 'not-a-sealed-payload' WHERE event_id = $1")
        .bind(uuid::Uuid::from_u128(61))
        .execute(&pool)
        .await
        .unwrap();

    let unopened = store.claim(TERMS).await;

    assert!(unopened.is_err());
    let aad = format!(
        "{}|UserRegistered|confirmation|primary",
        uuid::Uuid::from_u128(61)
    );
    let sealed = cipher().seal(b"not json", aad.as_bytes()).unwrap();
    sqlx::query("UPDATE mail_deliveries SET payload = $2 WHERE event_id = $1")
        .bind(uuid::Uuid::from_u128(61))
        .bind(sealed)
        .execute(&pool)
        .await
        .unwrap();
    clock.advance(PAST_LEASE);

    let unread = store.claim(TERMS).await;

    assert!(unread.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_lease_longer_than_the_calendar_ends_at_the_epoch(pool: PgPool) {
    let clock = clock();
    let store = store(&pool, &clock);
    write(&pool, &clock, &[intent(62, "primary", true)]).await;

    let claim = store
        .claim(LeaseTerms {
            lease: Duration::MAX,
            max_attempts: 3,
        })
        .await
        .unwrap();

    assert!(claim.is_some());
}
