use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use shared_domain::Locale;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::mail::{
    CurrencyCheck as _, CurrencyError, DeliveryKey, MailIntent, MailTemplate, TokenKind,
    TokenReference,
};
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::valkey::ValkeyStore;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use test_support::clock::FakeClock;
use user_domain::deletion::{AccountRemoval, AccountRemover as _, UserDeletionCleanup};
use user_domain::email_change::{
    Applied, Claim, EmailChangeError, EmailChangeRequest, EmailChangeStore as _, EventsFailed,
    RequestKind, RequestedChange, Settlement, Writes,
};
use user_domain::password_reset::PasswordResetStore as _;
use user_domain::session::SessionStore as _;
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::email_change_requests::{find_by_user, replace_on};
use user_infrastructure::persistence::{
    EmailChangeRequestsCleanup, PgAccountRemover, PgEmailChangeRequests, PgEmailChangeTokens,
    PgSessionStore, PgUserRepository,
};

use crate::sessions::session;
use crate::support::{WRITERS, at, busy_pool, context, id, record, valkey_settings};

fn hash(character: char) -> String {
    character.to_string().repeat(64)
}

fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

fn store(pool: &PgPool) -> PgEmailChangeRequests {
    let valkey = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    let cache = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), valkey);
    PgEmailChangeRequests::new(pool.clone(), mail_outbox(), cache)
}

/// Stores the user 1 on `ann@example.com` with `new@example.com` pending and the request of the
/// tokens `a` (confirmation) and `b` (cancellation), written with `sequence`.
async fn pending(pool: &PgPool, sequence: i64) {
    let mut ann = record(1, "ann@example.com");
    ann.two_factor_enabled = false;
    ann.pending_email = Some("new@example.com".to_owned());
    ann.confirmed = false;
    PgUserRepository::new(pool.clone())
        .save(&User::restore(ann))
        .await
        .unwrap();
    sqlx::query("UPDATE users SET email_change_seq = $1")
        .bind(sequence)
        .execute(pool)
        .await
        .unwrap();
    let request = EmailChangeRequest {
        sequence,
        ..EmailChangeRequest::issue(
            RequestedChange {
                confirmation_token_hash: hash('a'),
                cancellation_token_hash: hash('b'),
                user_id: id(1),
                old_email: "ann@example.com".to_owned(),
                new_email: "new@example.com".to_owned(),
            },
            at(0),
        )
    };
    let mut connection = pool.acquire().await.unwrap();
    assert!(replace_on(&mut connection, &request).await.unwrap());
}

fn message(event_type: &str) -> OutboxMessage {
    OutboxMessage {
        id: id(800),
        topic: "user.events.v1".to_owned(),
        key: id(1).to_string(),
        event_type: event_type.to_owned(),
        payload: "{}".to_owned(),
        occurred_at: at(0),
    }
}

fn notice() -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: id(800),
            event_type: "email.changed".to_owned(),
            subscriber: "email_changed".to_owned(),
            role: "old-address".to_owned(),
        },
        recipient: "ann@example.com".to_owned(),
        locale: Locale::En,
        template: MailTemplate::Notice,
        subject_key: "email_change.completed.subject".to_owned(),
        text_key: "email_change.completed.text".to_owned(),
        variables: BTreeMap::new(),
        token: None,
    }
}

fn claim(kind: RequestKind, token: char, seconds: u64) -> Claim<'static> {
    // The digests of the tests are 64 copies of one character; leak them for the borrow.
    let digest: &'static str = Box::leak(hash(token).into_boxed_str());
    Claim {
        kind,
        token_hash: digest,
        now: at(seconds),
        context: context(1),
    }
}

async fn settle(pool: &PgPool, claim: &Claim<'_>) -> Result<Settlement, EmailChangeError> {
    store(pool)
        .settle(claim, &|applied: Applied<'_>| {
            let mut writes = Writes::default();
            writes.outbox.push(message("email.changed"));
            if applied.kind == RequestKind::Confirm {
                writes.mails.push(notice());
            }
            Ok(writes)
        })
        .await
}

async fn count(pool: &PgPool, query: &'static str) -> i64 {
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

async fn user_of(pool: &PgPool) -> User {
    PgUserRepository::new(pool.clone())
        .find_by_id(&id(1).to_string())
        .await
        .unwrap()
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_confirmation_replaces_the_address_confirms_the_account_and_clears_the_request(
    pool: PgPool,
) {
    pending(&pool, 3).await;

    let settlement = settle(&pool, &claim(RequestKind::Confirm, 'a', 100))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Confirmed(id(1)));
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "new@example.com");
    assert_eq!(user.normalized_email(), "new@example.com");
    assert!(user.is_confirmed());
    assert_eq!(user.pending_email(), None);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_confirmation_spends_the_outstanding_reset_tokens_and_the_cancellation_keeps_them(
    pool: PgPool,
) {
    pending(&pool, 3).await;
    crate::password_reset_tokens::seed_owners(&pool).await;
    let resets = crate::password_reset_tokens::store(&pool);
    resets
        .issue(&crate::password_reset_tokens::issue(1, 'c'))
        .await
        .unwrap();
    resets
        .issue(&crate::password_reset_tokens::issue(2, 'd'))
        .await
        .unwrap();
    let unused = "SELECT COUNT(*) FROM password_reset_tokens WHERE is_used = FALSE";

    settle(&pool, &claim(RequestKind::Cancel, 'b', 100))
        .await
        .unwrap();
    assert_eq!(count(&pool, unused).await, 2);

    pending(&pool, 4).await;
    settle(&pool, &claim(RequestKind::Confirm, 'a', 100))
        .await
        .unwrap();
    assert_eq!(count(&pool, unused).await, 1);
    let spent: String =
        sqlx::query_scalar("SELECT user_id FROM password_reset_tokens WHERE is_used = TRUE")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(spent, id(1).to_string());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_confirmation_revokes_every_session_and_refresh_token_with_the_reason(pool: PgPool) {
    pending(&pool, 1).await;
    let sessions = PgSessionStore::new(pool.clone());
    let owner = id(1).to_string();
    for name in ["one", "two"] {
        sessions
            .insert_session(&session(name, &owner))
            .await
            .unwrap();
    }
    sessions
        .insert_refresh_token(&crate::sessions::token("t1", "one", &owner, 'c'))
        .await
        .unwrap();
    let seen = std::sync::Mutex::new(None);

    store(&pool)
        .settle(&claim(RequestKind::Confirm, 'a', 100), &|applied| {
            *seen.lock().unwrap() = Some(applied.revoked);
            Ok(Writes::default())
        })
        .await
        .unwrap();

    let revoked = seen.lock().unwrap().unwrap();
    assert_eq!((revoked.sessions, revoked.refresh_tokens), (2, 1));
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM auth_sessions WHERE revoked_reason = 'email_change'"
        )
        .await,
        2
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_cancellation_token_cannot_confirm_and_the_confirmation_token_cannot_cancel(
    pool: PgPool,
) {
    pending(&pool, 1).await;

    let confirm = settle(&pool, &claim(RequestKind::Confirm, 'b', 100))
        .await
        .unwrap();
    let cancel = settle(&pool, &claim(RequestKind::Cancel, 'a', 100))
        .await
        .unwrap();

    assert_eq!(confirm, Settlement::NotFound);
    assert_eq!(cancel, Settlement::NotFound);
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "ann@example.com");
    assert_eq!(user.pending_email(), Some("new@example.com"));
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_cancellation_drops_the_pending_address_and_keeps_the_account_and_its_sessions(
    pool: PgPool,
) {
    pending(&pool, 1).await;
    PgSessionStore::new(pool.clone())
        .insert_session(&session("one", &id(1).to_string()))
        .await
        .unwrap();

    let settlement = settle(&pool, &claim(RequestKind::Cancel, 'b', 100))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Cancelled);
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "ann@example.com");
    assert_eq!(user.pending_email(), None);
    assert!(!user.is_confirmed());
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM auth_sessions WHERE revoked_at IS NULL"
        )
        .await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM mail_deliveries").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_request_drops_the_pending_address_and_commits_before_the_refusal(pool: PgPool) {
    pending(&pool, 1).await;
    let after_expiry = 24 * 3_600 + 1;

    let settlement = settle(&pool, &claim(RequestKind::Confirm, 'a', after_expiry))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Expired);
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "ann@example.com");
    assert_eq!(user.pending_email(), None);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM outbox_messages").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_is_still_valid_at_the_very_instant_it_expires(pool: PgPool) {
    pending(&pool, 1).await;

    let settlement = settle(&pool, &claim(RequestKind::Confirm, 'a', 24 * 3_600))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Confirmed(id(1)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_request_can_still_be_cancelled(pool: PgPool) {
    pending(&pool, 1).await;

    let settlement = settle(&pool, &claim(RequestKind::Cancel, 'b', 48 * 3_600))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Cancelled);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_taken_between_the_check_and_the_write_is_a_taken_address(pool: PgPool) {
    pending(&pool, 1).await;
    let mut other = pool.begin().await.unwrap();
    PgUserRepository::new(pool.clone())
        .save_on(&mut other, &User::restore(record(2, "new@example.com")))
        .await
        .unwrap();
    let settling = {
        let pool = pool.clone();
        tokio::spawn(async move { settle(&pool, &claim(RequestKind::Confirm, 'a', 100)).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    other.commit().await.unwrap();

    let settlement = settling.await.unwrap().unwrap();

    assert_eq!(settlement, Settlement::Taken);
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "ann@example.com");
    assert_eq!(user.pending_email(), None);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_another_account_took_drops_the_pending_address(pool: PgPool) {
    pending(&pool, 1).await;
    PgUserRepository::new(pool.clone())
        .save(&User::restore(record(2, "New@Example.com")))
        .await
        .unwrap();

    let settlement = settle(&pool, &claim(RequestKind::Confirm, 'a', 100))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Taken);
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "ann@example.com");
    assert_eq!(user.pending_email(), None);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_superseded_request_is_spent_and_changes_nothing(pool: PgPool) {
    pending(&pool, 1).await;
    sqlx::query("UPDATE users SET email_change_seq = 2")
        .execute(&pool)
        .await
        .unwrap();

    let settlement = settle(&pool, &claim(RequestKind::Confirm, 'a', 100))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Superseded);
    let user = user_of(&pool).await;
    assert_eq!(user.email(), "ann@example.com");
    assert_eq!(user.pending_email(), Some("new@example.com"));
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        0
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_whose_address_is_not_the_pending_one_is_superseded(pool: PgPool) {
    pending(&pool, 1).await;
    sqlx::query("UPDATE users SET pending_email = 'other@example.com'")
        .execute(&pool)
        .await
        .unwrap();

    let settlement = settle(&pool, &claim(RequestKind::Cancel, 'b', 100))
        .await
        .unwrap();

    assert_eq!(settlement, Settlement::Superseded);
    assert_eq!(
        user_of(&pool).await.pending_email(),
        Some("other@example.com")
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_token_and_a_request_of_a_missing_account_are_not_found(pool: PgPool) {
    pending(&pool, 1).await;
    let unknown = settle(&pool, &claim(RequestKind::Confirm, 'z', 100))
        .await
        .unwrap();
    sqlx::query("DELETE FROM users")
        .execute(&pool)
        .await
        .unwrap();

    let orphan = settle(&pool, &claim(RequestKind::Confirm, 'a', 100))
        .await
        .unwrap();

    assert_eq!(unknown, Settlement::NotFound);
    assert_eq!(orphan, Settlement::NotFound);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_event_that_cannot_be_built_stores_nothing_and_the_token_still_works(pool: PgPool) {
    pending(&pool, 1).await;

    let error = store(&pool)
        .settle(&claim(RequestKind::Confirm, 'a', 100), &|_applied| {
            Err(EventsFailed)
        })
        .await
        .unwrap_err();

    assert_eq!(error, EmailChangeError::Events(EventsFailed));
    assert_eq!(user_of(&pool).await.email(), "ann@example.com");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
    let retry = settle(&pool, &claim(RequestKind::Confirm, 'a', 100))
        .await
        .unwrap();
    assert_eq!(retry, Settlement::Confirmed(id(1)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failed_outbox_write_rolls_the_settlement_back(pool: PgPool) {
    pending(&pool, 1).await;

    let error = store(&pool)
        .settle(&claim(RequestKind::Confirm, 'a', 100), &|_applied| {
            Ok(Writes {
                outbox: vec![OutboxMessage {
                    payload: "\u{0}".to_owned(),
                    ..message("email.changed")
                }],
                mails: Vec::new(),
            })
        })
        .await
        .unwrap_err();

    assert_eq!(error, EmailChangeError::Unavailable);
    assert_eq!(user_of(&pool).await.email(), "ann@example.com");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_confirmations_exactly_one_applies(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    pending(&pool, 1).await;
    let applied = Arc::new(AtomicUsize::new(0));

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let pool = pool.clone();
        let applied = Arc::clone(&applied);
        tasks.spawn(async move {
            store(&pool)
                .settle(&claim(RequestKind::Confirm, 'a', 100), &|_applied| {
                    applied.fetch_add(1, Ordering::SeqCst);
                    Ok(Writes::default())
                })
                .await
                .unwrap()
        });
    }
    let outcomes = tasks.join_all().await;

    let confirmed = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Settlement::Confirmed(_)))
        .count();
    assert_eq!(confirmed, 1);
    assert_eq!(applied.load(Ordering::SeqCst), 1);
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| **outcome == Settlement::NotFound)
            .count(),
        WRITERS - 1
    );
    assert_eq!(user_of(&pool).await.email(), "new@example.com");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_owner_of_a_token_is_read_without_using_it_up(pool: PgPool) {
    pending(&pool, 1).await;
    let store = store(&pool);

    let confirm = store.owner(RequestKind::Confirm, &hash('a')).await.unwrap();
    let cancel = store.owner(RequestKind::Cancel, &hash('b')).await.unwrap();
    let crossed = store.owner(RequestKind::Cancel, &hash('a')).await.unwrap();

    assert_eq!(confirm, Some(id(1)));
    assert_eq!(cancel, Some(id(1)));
    assert_eq!(crossed, None);
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_hash_longer_than_the_stored_one_matches_nothing_in_any_lookup(pool: PgPool) {
    pending(&pool, 1).await;
    let store = store(&pool);
    let check = PgEmailChangeTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    for (kind, token_kind, character) in [
        (RequestKind::Confirm, TokenKind::EmailChangeConfirm, 'a'),
        (RequestKind::Cancel, TokenKind::EmailChangeCancel, 'b'),
    ] {
        let overlong = format!("{}z", hash(character));

        assert_eq!(store.owner(kind, &overlong).await.unwrap(), None);
        assert!(
            !check
                .is_current(&TokenReference {
                    kind: token_kind,
                    hash: overlong.clone(),
                })
                .await
                .unwrap()
        );
        let settled = settle(
            &pool,
            &Claim {
                kind,
                token_hash: &overlong,
                now: at(60),
                context: context(1),
            },
        )
        .await
        .unwrap();
        assert_eq!(settled, Settlement::NotFound, "{kind:?}");
    }
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_request_of_a_user_reads_back_with_every_field(pool: PgPool) {
    pending(&pool, 4).await;
    let mut connection = pool.acquire().await.unwrap();

    let found = find_by_user(&mut connection, &id(1).to_string())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(found.confirmation_token_hash, hash('a'));
    assert_eq!(found.cancellation_token_hash, hash('b'));
    assert_eq!(found.old_email, "ann@example.com");
    assert_eq!(found.new_email, "new@example.com");
    assert_eq!(found.created_at, at(0));
    assert_eq!(found.expires_at, at(24 * 3_600));
    assert_eq!(found.sequence, 4);
    assert!(
        find_by_user(&mut connection, &id(2).to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_currency_check_follows_the_request_its_expiry_and_its_account(pool: PgPool) {
    pending(&pool, 1).await;
    let reference = |kind, character| TokenReference {
        kind,
        hash: hash(character),
    };
    let check =
        |seconds| PgEmailChangeTokens::new(pool.clone(), Arc::new(FakeClock::at(at(seconds))));
    let confirm = reference(TokenKind::EmailChangeConfirm, 'a');
    let cancel = reference(TokenKind::EmailChangeCancel, 'b');

    assert!(check(60).is_current(&confirm).await.unwrap());
    assert!(check(24 * 3_600).is_current(&confirm).await.unwrap());
    assert!(!check(24 * 3_600 + 1).is_current(&confirm).await.unwrap());
    // The cancellation mail stays current until the request is gone.
    assert!(check(48 * 3_600).is_current(&cancel).await.unwrap());
    assert!(
        !check(60)
            .is_current(&reference(TokenKind::EmailChangeConfirm, 'b'))
            .await
            .unwrap()
    );
    assert_eq!(
        check(60)
            .is_current(&reference(TokenKind::Confirmation, 'a'))
            .await,
        Err(CurrencyError::Unregistered)
    );

    sqlx::query("DELETE FROM users")
        .execute(&pool)
        .await
        .unwrap();
    assert!(!check(60).is_current(&confirm).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_of_a_user_id_that_is_not_the_canonical_uuid_text_is_not_current_and_does_not_fail(
    pool: PgPool,
) {
    pending(&pool, 1).await;
    let check = PgEmailChangeTokens::new(pool.clone(), Arc::new(FakeClock::at(at(60))));
    let confirm = TokenReference {
        kind: TokenKind::EmailChangeConfirm,
        hash: hash('a'),
    };
    let cancel = TokenReference {
        kind: TokenKind::EmailChangeCancel,
        hash: hash('b'),
    };
    assert!(check.is_current(&confirm).await.unwrap());
    assert!(check.is_current(&cancel).await.unwrap());

    for user_id in [
        "not-a-uuid".to_owned(),
        String::new(),
        format!("{{{}}}", id(1)),
        id(1).to_string().replace('-', ""),
    ] {
        sqlx::query("UPDATE email_change_requests SET user_id = $1")
            .bind(&user_id)
            .execute(&pool)
            .await
            .unwrap();

        assert!(!check.is_current(&confirm).await.unwrap(), "{user_id}");
        assert!(!check.is_current(&cancel).await.unwrap(), "{user_id}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_currency_check_of_a_closed_pool_is_a_store_failure(pool: PgPool) {
    let check = PgEmailChangeTokens::new(pool.clone(), Arc::new(FakeClock::at(at(0))));
    pool.close().await;

    let result = check
        .is_current(&TokenReference {
            kind: TokenKind::EmailChangeConfirm,
            hash: hash('a'),
        })
        .await;

    assert_eq!(result, Err(CurrencyError::Store));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_store(pool: PgPool) {
    let store = store(&pool);
    pool.close().await;

    let settled = store
        .settle(&claim(RequestKind::Confirm, 'a', 0), &|_applied| {
            Ok(Writes::default())
        })
        .await;
    let owner = store.owner(RequestKind::Confirm, &hash('a')).await;

    assert_eq!(settled, Err(EmailChangeError::Unavailable));
    assert_eq!(owner, Err(EmailChangeError::Unavailable));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_an_account_removes_its_request_and_only_its_request(pool: PgPool) {
    pending(&pool, 1).await;
    let users = PgUserRepository::new(pool.clone());
    users
        .save(&User::restore(record(2, "bob@example.com")))
        .await
        .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    replace_on(
        &mut connection,
        &EmailChangeRequest {
            sequence: 1,
            ..EmailChangeRequest::issue(
                RequestedChange {
                    confirmation_token_hash: hash('c'),
                    cancellation_token_hash: hash('d'),
                    user_id: id(2),
                    old_email: "bob@example.com".to_owned(),
                    new_email: "bobby@example.com".to_owned(),
                },
                at(0),
            )
        },
    )
    .await
    .unwrap();
    let valkey = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&valkey);
    let remover = PgAccountRemover::new(
        pool.clone(),
        CachedUserRepository::new(Arc::new(users.clone()), port),
    );
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(EmailChangeRequestsCleanup)];

    remover
        .remove(
            &AccountRemoval {
                user: user_of(&pool).await,
                revoked_at: at(50),
                outbox: Vec::new(),
            },
            &cleanups,
        )
        .await
        .unwrap();

    let remaining: Vec<String> = sqlx::query_scalar("SELECT user_id FROM email_change_requests")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, [id(2).to_string()]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confirmation_whose_session_table_fails_is_unavailable_and_settles_nothing(pool: PgPool) {
    pending(&pool, 1).await;
    crate::support::drop_table(&pool, "auth_sessions").await;

    let settled = settle(&pool, &claim(RequestKind::Confirm, 'a', 100)).await;

    assert_eq!(settled, Err(EmailChangeError::Unavailable));
    assert_eq!(user_of(&pool).await.email(), "ann@example.com");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_write_error_that_is_not_a_taken_address_is_not_retried(pool: PgPool) {
    pending(&pool, 1).await;
    // Refuses the first write of a confirmed address only; a sequence is not rolled back, so a
    // second attempt would pass and settle the request.
    for statement in [
        "CREATE SEQUENCE refusals",
        "CREATE FUNCTION refuse_once() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
         IF nextval('refusals') = 1 THEN RAISE EXCEPTION 'refused once'; END IF; \
         RETURN NEW; END $$",
        "CREATE TRIGGER refuse_once BEFORE UPDATE OF email ON users \
         FOR EACH ROW EXECUTE FUNCTION refuse_once()",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }

    let settled = settle(&pool, &claim(RequestKind::Confirm, 'a', 100)).await;

    assert_eq!(settled, Err(EmailChangeError::Unavailable));
    assert_eq!(user_of(&pool).await.email(), "ann@example.com");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}

async fn confirm_with(
    pool: &PgPool,
    revoker: Arc<crate::support::RecordingRevoker>,
) -> Result<Settlement, EmailChangeError> {
    store(pool)
        .with_credentials_revocation(
            user_infrastructure::persistence::CredentialsRevocation::through(revoker),
        )
        .settle(&claim(RequestKind::Confirm, 'a', 100), &|_| {
            Ok(Writes::default())
        })
        .await
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_confirmation_asks_for_the_credentials_of_the_old_address(pool: PgPool) {
    pending(&pool, 1).await;
    let revoker = crate::support::RecordingRevoker::new();

    confirm_with(&pool, Arc::clone(&revoker)).await.unwrap();

    assert_eq!(revoker.seen(), ["ann@example.com"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_revoker_that_fails_leaves_the_address_and_the_request_as_they_were(pool: PgPool) {
    pending(&pool, 1).await;

    let error = confirm_with(&pool, crate::support::RecordingRevoker::failing()).await;

    assert!(matches!(error, Err(EmailChangeError::Unavailable)));
    assert_eq!(user_of(&pool).await.email(), "ann@example.com");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM email_change_requests").await,
        1
    );
}
