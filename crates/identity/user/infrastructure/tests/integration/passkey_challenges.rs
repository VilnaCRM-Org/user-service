use std::sync::Arc;
use std::time::Duration;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::passkey::{
    ChallengeContext, PasskeyChallenge, PasskeyChallengeStore as _, PasskeyPurpose,
    PasskeyStoreError, StartedCeremony,
};
use user_infrastructure::persistence::PgPasskeyChallenges;

use crate::support::{WRITERS, at, busy_pool};

const TTL: Duration = Duration::from_mins(5);

fn challenge(id: &str, purpose: PasskeyPurpose) -> PasskeyChallenge {
    PasskeyChallenge::issue(
        id.to_owned(),
        purpose,
        StartedCeremony {
            challenge: "Y2hhbGxlbmdl".to_owned(),
            options: r#"{"publicKey":{}}"#.to_owned(),
            state: r#"{"state":1}"#.to_owned(),
        },
        at(0),
        TTL,
    )
}

fn for_user(id: &str, purpose: PasskeyPurpose, user_id: &str) -> PasskeyChallenge {
    challenge(id, purpose).with_context(ChallengeContext {
        email: Some("ann@example.com".to_owned()),
        initials: Some("AB".to_owned()),
        display_name: Some("Ann".to_owned()),
        user_id: Some(user_id.to_owned()),
        remember_me: true,
    })
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_challenge_reads_back_as_it_was_saved(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool);
    let saved = for_user("c1", PasskeyPurpose::Registration, "u1");
    store.save(&saved).await.unwrap();
    store
        .save(&challenge("c2", PasskeyPurpose::SignUp))
        .await
        .unwrap();

    assert_eq!(store.find_by_id("c1").await.unwrap(), Some(saved));
    assert_eq!(
        store.find_by_id("c2").await.unwrap().unwrap().context,
        ChallengeContext::default()
    );
    assert_eq!(store.find_by_id("missing").await.unwrap(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_parallel_claims_exactly_one_wins(options: PgPoolOptions, connect: PgConnectOptions) {
    let pool = busy_pool(options, connect).await;
    let store = Arc::new(PgPasskeyChallenges::new(pool));
    store
        .save(&challenge("c1", PasskeyPurpose::Authentication))
        .await
        .unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.spawn(async move {
            store
                .claim_active("c1", PasskeyPurpose::Authentication, at(10))
                .await
                .unwrap()
        });
    }
    let winners = tasks.join_all().await.into_iter().flatten().count();

    assert_eq!(winners, 1);
    let stored = store.find_by_id("c1").await.unwrap().unwrap();
    assert_eq!(stored.consumed_at, Some(at(10)));
    assert!(stored.is_consumed());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claim_wins_before_the_expiry_and_none_at_or_after_it(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool);
    for id in ["before", "at", "after"] {
        store
            .save(&challenge(id, PasskeyPurpose::SignUp))
            .await
            .unwrap();
    }
    let expiry = TTL.as_secs();

    let before = store
        .claim_active(
            "before",
            PasskeyPurpose::SignUp,
            at(expiry.saturating_sub(1)),
        )
        .await
        .unwrap();
    let on = store
        .claim_active("at", PasskeyPurpose::SignUp, at(expiry))
        .await
        .unwrap();
    let after = store
        .claim_active(
            "after",
            PasskeyPurpose::SignUp,
            at(expiry.saturating_add(1)),
        )
        .await
        .unwrap();

    assert!(before.is_some());
    assert!(on.is_none());
    assert!(after.is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claim_needs_the_purpose_the_challenge_was_issued_for(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool);
    store
        .save(&challenge("c1", PasskeyPurpose::SignUp))
        .await
        .unwrap();

    let wrong = store
        .claim_active("c1", PasskeyPurpose::Registration, at(1))
        .await
        .unwrap();
    let right = store
        .claim_active("c1", PasskeyPurpose::SignUp, at(1))
        .await
        .unwrap();

    assert!(wrong.is_none());
    assert_eq!(right.unwrap().consumed_at, Some(at(1)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claim_for_a_user_needs_that_user(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool);
    store
        .save(&for_user("c1", PasskeyPurpose::Registration, "u1"))
        .await
        .unwrap();

    let other = store
        .claim_active_for_user("c1", PasskeyPurpose::Registration, "u2", at(1))
        .await
        .unwrap();
    let owner = store
        .claim_active_for_user("c1", PasskeyPurpose::Registration, "u1", at(1))
        .await
        .unwrap();
    let again = store
        .claim_active_for_user("c1", PasskeyPurpose::Registration, "u1", at(2))
        .await
        .unwrap();

    assert!(other.is_none());
    assert!(owner.is_some());
    assert!(again.is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_challenge_is_deleted_once(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool);
    store
        .save(&challenge("c1", PasskeyPurpose::SignUp))
        .await
        .unwrap();

    assert!(store.delete("c1").await.unwrap());
    assert!(!store.delete("c1").await.unwrap());
    assert_eq!(store.find_by_id("c1").await.unwrap(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_purge_removes_the_expired_challenges_only(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool);
    let expiry = TTL.as_secs();
    store
        .save(&challenge("old", PasskeyPurpose::SignUp))
        .await
        .unwrap();
    store
        .claim_active("old", PasskeyPurpose::SignUp, at(1))
        .await
        .unwrap();
    store
        .save(&challenge("lapsed", PasskeyPurpose::SignUp))
        .await
        .unwrap();
    let mut live = challenge("live", PasskeyPurpose::SignUp);
    live.expires_at = at(expiry.saturating_add(100));
    store.save(&live).await.unwrap();

    let purged = store.purge_expired(at(expiry)).await.unwrap();

    assert_eq!(purged, 2);
    assert!(store.find_by_id("live").await.unwrap().is_some());
    assert_eq!(store.find_by_id("old").await.unwrap(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_store(pool: PgPool) {
    let store = PgPasskeyChallenges::new(pool.clone());
    pool.close().await;
    let saved = challenge("c1", PasskeyPurpose::SignUp);

    assert_eq!(store.save(&saved).await, Err(PasskeyStoreError));
    assert_eq!(store.find_by_id("c1").await, Err(PasskeyStoreError));
    assert_eq!(
        store
            .claim_active("c1", PasskeyPurpose::SignUp, at(0))
            .await,
        Err(PasskeyStoreError)
    );
    assert_eq!(
        store
            .claim_active_for_user("c1", PasskeyPurpose::Registration, "u1", at(0))
            .await,
        Err(PasskeyStoreError)
    );
    assert_eq!(store.delete("c1").await, Err(PasskeyStoreError));
    assert_eq!(store.purge_expired(at(0)).await, Err(PasskeyStoreError));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_with_an_unknown_purpose_is_an_unavailable_store(pool: PgPool) {
    sqlx::query("ALTER TABLE passkey_challenges DROP CONSTRAINT passkey_challenges_purpose_check")
        .execute(&pool)
        .await
        .unwrap();
    let store = PgPasskeyChallenges::new(pool.clone());
    store
        .save(&challenge("c1", PasskeyPurpose::SignUp))
        .await
        .unwrap();
    sqlx::query("UPDATE passkey_challenges SET purpose = 'other'")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(store.find_by_id("c1").await, Err(PasskeyStoreError));
}
