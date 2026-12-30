//! A password reset, a password change, a sign-out of every session and a confirmed e-mail change
//! revoke the OAuth credentials of the user, in the transaction of the change, and only theirs.

use std::sync::Arc;

use oauth_domain::client::{Client, ClientId};
use oauth_domain::repository::ClientRepository as _;
use oauth_infrastructure::persistence::client::PgClientRepository;
use service::oauth_revocation::{OAuthCredentialsReset, account_revocation};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Clock, Uuid};
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use test_support::users::record;
use user_domain::email_change::{
    Applied, Claim, EmailChangeRequest, EmailChangeStore as _, EmailChangeWrite, RequestKind,
    RequestedChange, Writes,
};
use user_domain::password_reset::{
    PasswordResetConfirmation, PasswordResetConfirmer as _, PasswordResetToken,
};
use user_domain::profile::{OtherSessions, ProfileChange, ProfileStore as _};
use user_domain::session::{RevocationReason, SessionSignOut as _};
use user_domain::user::{EventContext, User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::email_change_requests::replace_on;
use user_infrastructure::persistence::password_reset_tokens::insert;
use user_infrastructure::persistence::{
    PgEmailChangeRequests, PgPasswordResetConfirmer, PgProfileStore, PgSessionSignOut,
    PgUserRepository,
};

use crate::support::no_mail_limit;

use crate::oauth_deletion::{ANN, BOB, issue, now, revoked};

const ANN_ID: &str = "00000000-0000-4000-8000-000000000001";
const NEW_EMAIL: &str = "new@example.com";

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(now()))
}

fn cache(pool: &PgPool, clock: &Arc<dyn Clock>) -> CachedUserRepository {
    CachedUserRepository::new(
        Arc::new(PgUserRepository::new(pool.clone())),
        Arc::new(FakeKeyValueStore::new(Arc::clone(clock))),
    )
}

fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

/// The client, the stored user Ann, and the credentials of Ann and of Bob.
async fn seed(pool: &PgPool, clock: &Arc<dyn Clock>, user: &User) {
    PgClientRepository::new(pool.clone())
        .save(&Client::new(
            ClientId::parse("alpha").unwrap(),
            "Alpha".to_owned(),
            None,
        ))
        .await
        .unwrap();
    PgUserRepository::new(pool.clone())
        .save(user)
        .await
        .unwrap();
    issue(pool, clock, "ann", ANN).await;
    issue(pool, clock, "bob", BOB).await;
}

fn ann() -> User {
    User::restore(record(ANN_ID, ANN))
}

async fn assert_only_ann_revoked(pool: &PgPool, clock: &Arc<dyn Clock>) {
    assert_eq!(revoked(pool, clock, "ann").await, [true, true, true]);
    assert_eq!(revoked(pool, clock, "bob").await, [false, false, false]);
}

fn message() -> OutboxMessage {
    OutboxMessage {
        id: Uuid::parse("00000000-0000-4000-8000-0000000000aa").unwrap(),
        topic: "user.events.v1".to_owned(),
        key: ANN_ID.to_owned(),
        event_type: "user.updated".to_owned(),
        payload: "{}".to_owned(),
        occurred_at: now(),
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_reset_revokes_the_oauth_credentials_of_the_user_only(pool: PgPool) {
    let clock = clock();
    seed(&pool, &clock, &ann()).await;
    let hash = "a".repeat(64);
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    insert(
        work.connection(),
        &PasswordResetToken::issue(
            hash.clone(),
            ann().id(),
            now(),
            std::time::Duration::from_hours(1),
        ),
    )
    .await
    .unwrap();
    work.commit().await.unwrap();
    let mut owner = ann();
    owner.set_password_hash("$2y$12$newhash".to_owned());
    let confirmer =
        PgPasswordResetConfirmer::new(pool.clone(), mail_outbox(), cache(&pool, &clock));

    confirmer
        .confirm(
            &PasswordResetConfirmation {
                token_hash: hash,
                user: owner,
                now: now(),
                revocation: Arc::new(|_| Ok(message())),
                outbox: Vec::new(),
                mails: Vec::new(),
            },
            &[Arc::new(OAuthCredentialsReset)],
        )
        .await
        .unwrap();

    assert_only_ann_revoked(&pool, &clock).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_revokes_the_oauth_credentials_of_the_user_only(pool: PgPool) {
    let clock = clock();
    seed(&pool, &clock, &ann()).await;
    let store = PgProfileStore::new(
        pool.clone(),
        cache(&pool, &clock),
        mail_outbox(),
        Arc::clone(&clock),
        no_mail_limit(),
    )
    .with_credentials_revocation(account_revocation());
    let mut owner = ann();
    owner.set_password_hash("$2y$12$new".to_owned());

    store
        .store(
            &ProfileChange {
                checked: None,
                user: &owner,
                revoke_others: Some(OtherSessions {
                    keep_session_id: None,
                    at: now(),
                }),
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_| Ok(vec![message()]),
        )
        .await
        .unwrap();

    assert_only_ann_revoked(&pool, &clock).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_profile_update_that_keeps_the_password_keeps_the_oauth_credentials(pool: PgPool) {
    let clock = clock();
    seed(&pool, &clock, &ann()).await;
    let store = PgProfileStore::new(
        pool.clone(),
        cache(&pool, &clock),
        mail_outbox(),
        Arc::clone(&clock),
        no_mail_limit(),
    )
    .with_credentials_revocation(account_revocation());

    store
        .store(
            &ProfileChange {
                checked: None,
                user: &ann(),
                revoke_others: None,
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_| Ok(vec![message()]),
        )
        .await
        .unwrap();

    assert_eq!(revoked(&pool, &clock, "ann").await, [false, false, false]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn signing_out_of_every_session_revokes_the_oauth_credentials_of_the_user_only(pool: PgPool) {
    let clock = clock();
    seed(&pool, &clock, &ann()).await;
    let sign_out =
        PgSessionSignOut::new(pool.clone()).with_credentials_revocation(account_revocation());

    sign_out
        .sign_out_all(ANN_ID, now(), RevocationReason::UserInitiated, &|_| {
            Ok(vec![message()])
        })
        .await
        .unwrap();

    assert_only_ann_revoked(&pool, &clock).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn signing_out_of_every_session_of_an_unknown_user_revokes_nothing(pool: PgPool) {
    let clock = clock();
    seed(&pool, &clock, &ann()).await;
    let sign_out =
        PgSessionSignOut::new(pool.clone()).with_credentials_revocation(account_revocation());

    sign_out
        .sign_out_all(
            "00000000-0000-4000-8000-000000000009",
            now(),
            RevocationReason::UserInitiated,
            &|_| Ok(Vec::new()),
        )
        .await
        .unwrap();

    assert_eq!(revoked(&pool, &clock, "ann").await, [false, false, false]);
    assert_eq!(revoked(&pool, &clock, "bob").await, [false, false, false]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn confirming_an_email_change_revokes_the_credentials_of_the_old_address_only(pool: PgPool) {
    let clock = clock();
    let mut pending = record(ANN_ID, ANN);
    pending.pending_email = Some(NEW_EMAIL.to_owned());
    pending.confirmed = false;
    seed(&pool, &clock, &User::restore(pending)).await;
    sqlx::query("UPDATE users SET email_change_seq = 1")
        .execute(&pool)
        .await
        .unwrap();
    let confirmation = "a".repeat(64);
    let mut connection = pool.acquire().await.unwrap();
    assert!(
        replace_on(
            &mut connection,
            &EmailChangeRequest {
                sequence: 1,
                ..EmailChangeRequest::issue(
                    RequestedChange {
                        confirmation_token_hash: confirmation.clone(),
                        cancellation_token_hash: "b".repeat(64),
                        user_id: ann().id(),
                        old_email: ANN.to_owned(),
                        new_email: NEW_EMAIL.to_owned(),
                    },
                    now(),
                )
            },
        )
        .await
        .unwrap()
    );
    drop(connection);
    let store = PgEmailChangeRequests::new(pool.clone(), mail_outbox(), cache(&pool, &clock))
        .with_credentials_revocation(account_revocation());

    store
        .settle(
            &Claim {
                kind: RequestKind::Confirm,
                token_hash: &confirmation,
                now: now(),
                context: EventContext {
                    event_id: ann().id(),
                    occurred_at: now(),
                },
            },
            &|_: Applied<'_>| Ok(Writes::default()),
        )
        .await
        .unwrap();

    assert_only_ann_revoked(&pool, &clock).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn cancelling_an_email_change_keeps_the_oauth_credentials(pool: PgPool) {
    let clock = clock();
    let mut pending = record(ANN_ID, ANN);
    pending.pending_email = Some(NEW_EMAIL.to_owned());
    seed(&pool, &clock, &User::restore(pending)).await;
    sqlx::query("UPDATE users SET email_change_seq = 1")
        .execute(&pool)
        .await
        .unwrap();
    let cancellation = "b".repeat(64);
    let mut connection = pool.acquire().await.unwrap();
    replace_on(
        &mut connection,
        &EmailChangeRequest {
            sequence: 1,
            ..EmailChangeRequest::issue(
                RequestedChange {
                    confirmation_token_hash: "a".repeat(64),
                    cancellation_token_hash: cancellation.clone(),
                    user_id: ann().id(),
                    old_email: ANN.to_owned(),
                    new_email: NEW_EMAIL.to_owned(),
                },
                now(),
            )
        },
    )
    .await
    .unwrap();
    drop(connection);
    let store = PgEmailChangeRequests::new(pool.clone(), mail_outbox(), cache(&pool, &clock))
        .with_credentials_revocation(account_revocation());

    store
        .settle(
            &Claim {
                kind: RequestKind::Cancel,
                token_hash: &cancellation,
                now: now(),
                context: EventContext {
                    event_id: ann().id(),
                    occurred_at: now(),
                },
            },
            &|_: Applied<'_>| Ok(Writes::default()),
        )
        .await
        .unwrap();

    assert_eq!(revoked(&pool, &clock, "ann").await, [false, false, false]);
}
