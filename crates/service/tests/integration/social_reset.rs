//! A password reset unlinks the provider accounts of the user, records each as an unlink and
//! publishes the unlink event, in the transaction of the reset, and only for that user.

use std::sync::Arc;

use service::social_reset::SocialIdentitiesReset;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Clock, Uuid};
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::kv::FakeKeyValueStore;
use test_support::users::record;
use user_domain::password_reset::{
    PasswordResetConfirmation, PasswordResetConfirmer as _, PasswordResetToken,
};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::password_reset_tokens::insert;
use user_infrastructure::persistence::{PgPasswordResetConfirmer, PgUserRepository};

use crate::oauth_deletion::now;

const ANN_ID: &str = "00000000-0000-4000-8000-000000000001";
const BOB_ID: &str = "00000000-0000-4000-8000-000000000002";

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(now()))
}

fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

fn user(id: &str, email: &str) -> User {
    User::restore(record(id, email))
}

async fn link(pool: &PgPool, number: u32, provider: &str, user_id: &str) {
    sqlx::query(
        "INSERT INTO social_identities (id, provider, provider_id, user_id, created_at, last_used_at) \
         VALUES ($1, $2, $3, $4, now(), now())",
    )
    .bind(format!("identity-{number}"))
    .bind(provider)
    .bind(format!("{provider}-account-{number}"))
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, statement: &'static str) -> i64 {
    sqlx::query_scalar(statement).fetch_one(pool).await.unwrap()
}

async fn reset(pool: &PgPool, owner: User, hook: SocialIdentitiesReset) {
    let hash = "a".repeat(64);
    let mut work = UnitOfWork::begin(pool).await.unwrap();
    insert(
        work.connection(),
        &PasswordResetToken::issue(
            hash.clone(),
            owner.id(),
            now(),
            std::time::Duration::from_hours(1),
        ),
    )
    .await
    .unwrap();
    work.commit().await.unwrap();
    let clock = clock();
    let confirmer = PgPasswordResetConfirmer::new(
        pool.clone(),
        mail_outbox(),
        CachedUserRepository::new(
            Arc::new(PgUserRepository::new(pool.clone())),
            Arc::new(FakeKeyValueStore::new(clock)),
        ),
    );
    let mut renewed = owner;
    renewed.set_password_hash("$2y$12$newhash".to_owned());
    confirmer
        .confirm(
            &PasswordResetConfirmation {
                token_hash: hash,
                user: renewed,
                now: now(),
                revocation: Arc::new(|_| {
                    Ok(OutboxMessage {
                        id: Uuid::parse("00000000-0000-4000-8000-0000000000aa").unwrap(),
                        topic: "user.events.v1".to_owned(),
                        key: ANN_ID.to_owned(),
                        event_type: "user.updated".to_owned(),
                        payload: "{}".to_owned(),
                        occurred_at: now(),
                    })
                }),
                outbox: Vec::new(),
                mails: Vec::new(),
            },
            &[Arc::new(hook)],
        )
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_reset_unlinks_the_provider_accounts_of_the_user_only(pool: PgPool) {
    let ann = user(ANN_ID, "ann@example.com");
    PgUserRepository::new(pool.clone())
        .save(&ann)
        .await
        .unwrap();
    PgUserRepository::new(pool.clone())
        .save(&user(BOB_ID, "bob@example.com"))
        .await
        .unwrap();
    link(&pool, 1, "github", ANN_ID).await;
    link(&pool, 2, "google", ANN_ID).await;
    link(&pool, 3, "github", BOB_ID).await;
    let hook = SocialIdentitiesReset::new(
        "user.events.v1".to_owned(),
        clock(),
        Arc::new(SequenceUuidGenerator::starting_at(500)),
    );

    reset(&pool, ann, hook).await;

    let left: Vec<String> = sqlx::query_scalar("SELECT user_id FROM social_identities")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, [BOB_ID]);
    let tombstones: Vec<(String, String)> =
        sqlx::query_as("SELECT user_id, provider FROM social_identity_unlinks ORDER BY provider")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        tombstones,
        [
            (ANN_ID.to_owned(), "github".to_owned()),
            (ANN_ID.to_owned(), "google".to_owned())
        ]
    );
    let events = count(
        &pool,
        "SELECT count(*) FROM outbox_messages WHERE event_type = 'oauth.social_identity_unlinked'",
    )
    .await;
    assert_eq!(events, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_user_without_links_has_nothing_unlinked(pool: PgPool) {
    let ann = user(ANN_ID, "ann@example.com");
    PgUserRepository::new(pool.clone())
        .save(&ann)
        .await
        .unwrap();
    let hook = SocialIdentitiesReset::new(
        "user.events.v1".to_owned(),
        clock(),
        Arc::new(SequenceUuidGenerator::starting_at(500)),
    );

    reset(&pool, ann, hook).await;

    assert_eq!(
        count(&pool, "SELECT count(*) FROM social_identity_unlinks").await,
        0
    );
}
