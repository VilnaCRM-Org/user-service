use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};
use user_domain::session::{
    RevocationReason, RevokedCount, SessionSignOut as _, SessionStore as _, SignOutError,
};
use user_domain::user::UserRepository as _;
use user_infrastructure::persistence::{
    CredentialsRevocation, PgSessionSignOut, PgSessionStore, PgUserRepository,
};

use crate::sessions::{session, token};
use crate::support::{RecordingRevoker, at, id, record};

fn message(number: u128) -> OutboxMessage {
    OutboxMessage {
        id: id(number),
        topic: "user.events.v1".to_owned(),
        key: "u1".to_owned(),
        event_type: "user.session.revoked".to_owned(),
        payload: "{}".to_owned(),
        occurred_at: at(5),
    }
}

async fn outbox_rows(pool: &PgPool) -> i64 {
    sqlx::query("SELECT count(*) AS n FROM outbox_messages")
        .fetch_one(pool)
        .await
        .unwrap()
        .get("n")
}

async fn seed(pool: &PgPool) -> PgSessionStore {
    let store = PgSessionStore::new(pool.clone());
    for (session_id, user_id, hash) in [("s1", "u1", 'a'), ("s2", "u1", 'b'), ("s3", "u2", 'c')] {
        store
            .insert_session(&session(session_id, user_id))
            .await
            .unwrap();
        store
            .insert_refresh_token(&token(
                &format!("t-{session_id}"),
                session_id,
                user_id,
                hash,
            ))
            .await
            .unwrap();
    }
    store
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn one_sign_out_revokes_the_session_and_its_tokens_and_writes_the_event(pool: PgPool) {
    let store = seed(&pool).await;
    let sign_out = PgSessionSignOut::new(pool.clone());

    let existed = sign_out
        .sign_out("s1", at(20), &[message(1)])
        .await
        .unwrap();

    let revoked = store.find_session("s1", at(30)).await.unwrap().unwrap();
    let other = store.find_session("s2", at(30)).await.unwrap().unwrap();
    assert!(existed);
    assert_eq!(revoked.revoked_reason, Some(RevocationReason::Logout));
    assert!(other.revoked_at.is_none());
    assert!(
        store
            .find_refresh_token(&"a".repeat(64), at(30))
            .await
            .unwrap()
            .unwrap()
            .is_revoked()
    );
    assert!(
        !store
            .find_refresh_token(&"b".repeat(64), at(30))
            .await
            .unwrap()
            .unwrap()
            .is_revoked()
    );
    assert_eq!(outbox_rows(&pool).await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_sign_out_of_the_same_session_is_harmless(pool: PgPool) {
    seed(&pool).await;
    let sign_out = PgSessionSignOut::new(pool.clone());
    sign_out
        .sign_out("s1", at(20), &[message(1)])
        .await
        .unwrap();

    let existed = sign_out
        .sign_out("s1", at(30), &[message(2)])
        .await
        .unwrap();

    assert!(existed);
    assert_eq!(outbox_rows(&pool).await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_session_that_does_not_exist_writes_no_event(pool: PgPool) {
    let sign_out = PgSessionSignOut::new(pool.clone());

    let existed = sign_out
        .sign_out("missing", at(20), &[message(1)])
        .await
        .unwrap();

    assert!(!existed);
    assert_eq!(outbox_rows(&pool).await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn signing_out_everywhere_revokes_every_session_of_the_user_only(pool: PgPool) {
    let store = seed(&pool).await;
    let sign_out = PgSessionSignOut::new(pool.clone());

    let count = sign_out
        .sign_out_all("u1", at(20), RevocationReason::UserInitiated, &|count| {
            assert_eq!(count.sessions, 2);
            Ok(vec![message(1)])
        })
        .await
        .unwrap();

    assert_eq!(
        count,
        RevokedCount {
            sessions: 2,
            refresh_tokens: 2
        }
    );
    for revoked in ["s1", "s2"] {
        let found = store.find_session(revoked, at(30)).await.unwrap().unwrap();
        assert_eq!(found.revoked_reason, Some(RevocationReason::UserInitiated));
    }
    assert!(
        store
            .find_session("s3", at(30))
            .await
            .unwrap()
            .unwrap()
            .revoked_at
            .is_none()
    );
    assert_eq!(outbox_rows(&pool).await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_event_that_cannot_be_built_keeps_nothing(pool: PgPool) {
    let store = seed(&pool).await;
    let sign_out = PgSessionSignOut::new(pool.clone());

    let error = sign_out
        .sign_out_all("u1", at(20), RevocationReason::UserInitiated, &|_| {
            Err("broken".into())
        })
        .await
        .unwrap_err();

    assert!(matches!(error, SignOutError::Event(_)));
    assert!(
        store
            .find_session("s1", at(30))
            .await
            .unwrap()
            .unwrap()
            .revoked_at
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_database_that_fails_is_a_store_error(pool: PgPool) {
    let sign_out = PgSessionSignOut::new(pool.clone());
    pool.close().await;

    let one = sign_out.sign_out("s1", at(20), &[]).await.unwrap_err();
    let all = sign_out
        .sign_out_all("u1", at(20), RevocationReason::UserInitiated, &|_| {
            Ok(Vec::new())
        })
        .await
        .unwrap_err();

    assert!(matches!(one, SignOutError::Store(_)));
    assert!(matches!(all, SignOutError::Store(_)));
}

async fn stored_ann(pool: &PgPool) {
    PgUserRepository::new(pool.clone())
        .save(&user_domain::user::User::restore(record(
            1,
            "ann@example.com",
        )))
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn signing_out_everywhere_asks_for_the_credentials_of_the_address_of_the_user(pool: PgPool) {
    stored_ann(&pool).await;
    let revoker = RecordingRevoker::new();
    let sign_out = PgSessionSignOut::new(pool.clone()).with_credentials_revocation(
        CredentialsRevocation::through(std::sync::Arc::<RecordingRevoker>::clone(&revoker)),
    );

    sign_out
        .sign_out_all(
            &id(1).to_string(),
            at(20),
            RevocationReason::UserInitiated,
            &|_| Ok(vec![message(1)]),
        )
        .await
        .unwrap();
    sign_out
        .sign_out_all(
            &id(2).to_string(),
            at(20),
            RevocationReason::UserInitiated,
            &|_| Ok(Vec::new()),
        )
        .await
        .unwrap();

    assert_eq!(revoker.seen(), ["ann@example.com"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_user_id_that_is_not_the_canonical_uuid_text_names_no_account_and_does_not_fail(
    pool: PgPool,
) {
    stored_ann(&pool).await;
    let revoker = RecordingRevoker::new();
    let sign_out = PgSessionSignOut::new(pool.clone()).with_credentials_revocation(
        CredentialsRevocation::through(std::sync::Arc::<RecordingRevoker>::clone(&revoker)),
    );
    let canonical = id(1).to_string();

    for user_id in [
        "not-a-uuid".to_owned(),
        String::new(),
        format!("{{{canonical}}}"),
        canonical.replace('-', ""),
        format!("{canonical}0"),
    ] {
        sign_out
            .sign_out_all(&user_id, at(20), RevocationReason::UserInitiated, &|_| {
                Ok(Vec::new())
            })
            .await
            .unwrap();
    }
    assert_eq!(revoker.seen(), Vec::<String>::new());

    sign_out
        .sign_out_all(&canonical, at(20), RevocationReason::UserInitiated, &|_| {
            Ok(Vec::new())
        })
        .await
        .unwrap();
    assert_eq!(revoker.seen(), ["ann@example.com"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_revoker_that_fails_rolls_the_sign_out_of_every_session_back(pool: PgPool) {
    stored_ann(&pool).await;
    let store = PgSessionStore::new(pool.clone());
    store
        .insert_session(&session("s1", &id(1).to_string()))
        .await
        .unwrap();
    let sign_out = PgSessionSignOut::new(pool.clone())
        .with_credentials_revocation(CredentialsRevocation::through(RecordingRevoker::failing()));

    let error = sign_out
        .sign_out_all(
            &id(1).to_string(),
            at(20),
            RevocationReason::UserInitiated,
            &|_| Ok(vec![message(1)]),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, SignOutError::Event(_)));
    assert!(
        store
            .find_session("s1", at(30))
            .await
            .unwrap()
            .unwrap()
            .revoked_at
            .is_none()
    );
    assert_eq!(outbox_rows(&pool).await, 0);
}
