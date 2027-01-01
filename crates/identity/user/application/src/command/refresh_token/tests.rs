use std::net::IpAddr;
use std::time::{Duration, SystemTime};

use shared_domain::{AuditKind, AuditSubject, Uuid};
use test_support::users::InMemoryUsers;
use user_domain::credential::TokenHash as _;
use user_domain::session::{PendingTwoFactor, RefreshToken, RevocationReason, SessionStore as _};

use super::doubles::{CountingSecrets, Failing, MemoryStore, Parts, Rig, SESSION_ID};
use super::{RefreshError, RefreshFailure, RefreshTokenRequest};
use crate::command::sign_in::doubles::{FixedIssuer, USER_ID};
use crate::command::sign_in::session::IssuedTokens;

/// The address that refreshes; the session was opened from another one.
const CLIENT: &str = "198.51.100.4";

fn request(secret: &str) -> RefreshTokenRequest {
    RefreshTokenRequest {
        refresh_token: secret.to_owned(),
        client_address: CLIENT.to_owned(),
    }
}

fn after(time: SystemTime, seconds: u64) -> SystemTime {
    time.checked_add(Duration::from_secs(seconds)).unwrap()
}

async fn refresh(rig: &Rig, secret: &str) -> Result<IssuedTokens, RefreshError> {
    rig.handler.refresh(&request(secret)).await
}

fn invalid(result: &Result<IssuedTokens, RefreshError>) {
    assert!(
        matches!(result, Err(RefreshError::Invalid)),
        "expected an invalid token, got {result:?}"
    );
}

fn failure(result: Result<IssuedTokens, RefreshError>) -> RefreshFailure {
    match result {
        Err(RefreshError::Failed(failure)) => failure,
        other => panic!("expected a failure, got {other:?}"),
    }
}

fn session_is_revoked(rig: &Rig) -> bool {
    rig.store.session(SESSION_ID).is_revoked()
}

fn every_token_is_revoked(rig: &Rig) -> bool {
    rig.store
        .tokens
        .lock()
        .unwrap()
        .iter()
        .all(RefreshToken::is_revoked)
}

#[test]
fn the_request_does_not_show_the_token() {
    let shown = format!("{:?}", request("secret-0"));

    assert!(!shown.contains("secret-0"), "{shown}");
}

#[test]
fn the_errors_say_what_the_client_reads_and_nothing_else() {
    assert_eq!(RefreshError::Invalid.to_string(), "Invalid refresh token.");
    assert_eq!(
        RefreshError::from(user_domain::session::SessionStoreError).to_string(),
        "the token refresh failed"
    );
}

#[tokio::test]
async fn an_active_token_is_rotated_and_answered_with_a_new_pair() {
    let rig = Parts::default().rig();

    let issued = refresh(&rig, "secret-0").await.unwrap();

    assert_eq!(issued.access_token, format!("jwt:{USER_ID}:{SESSION_ID}"));
    assert_eq!(issued.refresh_token, "secret-1");
    let old = rig.store.token("digest:secret-0");
    assert_eq!(old.rotated_at, Some(rig.now()));
    let new = rig.store.token("digest:secret-1");
    assert_eq!(new.session_id, SESSION_ID);
    assert_eq!(new.user_id, USER_ID);
    assert_eq!(new.expires_at, after(rig.now(), 720 * 3_600));
    assert!(!new.is_rotated());
    assert_eq!(rig.store.active_tokens(), 1);
    assert!(!session_is_revoked(&rig));
}

#[tokio::test]
async fn the_rotation_is_written_to_the_audit_channel_with_the_session_and_the_callers_address() {
    let rig = Parts::default().rig();

    refresh(&rig, "secret-0").await.unwrap();

    let events = rig.audit.events();
    let [event] = events.as_slice() else {
        panic!("expected one event, got {events:?}");
    };
    assert_eq!(event.kind, AuditKind::TokenRefresh);
    assert_eq!(
        event.subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
    assert_eq!(event.session_id, Some(Uuid::parse(SESSION_ID).unwrap()));
    assert_eq!(event.client_ip, Some(CLIENT.parse::<IpAddr>().unwrap()));
    assert_eq!(event.reason, None);
}

#[tokio::test]
async fn a_session_without_a_usable_id_and_a_caller_without_an_address_still_leave_an_event() {
    let rig = Parts::default().rig();
    rig.store.sessions.lock().unwrap()[0].id = "not-a-uuid".to_owned();
    rig.store.tokens.lock().unwrap()[0].session_id = "not-a-uuid".to_owned();
    let request = RefreshTokenRequest {
        client_address: "unknown".to_owned(),
        ..request("secret-0")
    };

    rig.handler.refresh(&request).await.unwrap();

    let events = rig.audit.events();
    let [event] = events.as_slice() else {
        panic!("expected one event, got {events:?}");
    };
    assert_eq!((event.session_id, event.client_ip), (None, None));
}

#[tokio::test]
async fn a_token_that_is_unknown_expired_or_revoked_is_invalid() {
    let rig = Parts::default().rig();
    invalid(&refresh(&rig, "unknown").await);

    rig.clock.advance(Duration::from_secs(3_601));
    invalid(&refresh(&rig, "secret-0").await);

    let rig = Parts::default().rig();
    rig.store.with_token("digest:secret-0", |token| {
        token.revoked_at = Some(SystemTime::UNIX_EPOCH);
    });
    invalid(&refresh(&rig, "secret-0").await);
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_token_whose_session_is_gone_revoked_or_over_is_invalid() {
    let rig = Parts::default().rig();
    rig.store.sessions.lock().unwrap().clear();
    invalid(&refresh(&rig, "secret-0").await);

    let rig = Parts::default().rig();
    rig.store.sessions.lock().unwrap()[0]
        .revoke(SystemTime::UNIX_EPOCH, RevocationReason::UserInitiated);
    invalid(&refresh(&rig, "secret-0").await);

    let rig = Parts::default().rig();
    rig.clock.advance(Duration::from_secs(901));
    rig.store.with_token("digest:secret-0", |token| {
        token.expires_at = after(SystemTime::UNIX_EPOCH, 10_000);
    });
    invalid(&refresh(&rig, "secret-0").await);
}

#[tokio::test]
async fn a_token_whose_owner_is_gone_is_invalid() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::default()
    }
    .rig();

    invalid(&refresh(&rig, "secret-0").await);
}

#[tokio::test]
async fn a_rotated_token_is_accepted_once_inside_the_grace_window_and_supersedes_the_successor() {
    let rig = Parts::default().rig();
    let first = refresh(&rig, "secret-0").await.unwrap();
    rig.clock.advance(Duration::from_secs(10));

    let second = refresh(&rig, "secret-0").await.unwrap();

    assert_eq!(first.refresh_token, "secret-1");
    assert_eq!(second.refresh_token, "secret-2");
    assert!(rig.store.token("digest:secret-0").grace_used);
    assert!(rig.store.token("digest:secret-1").is_rotated());
    assert_eq!(rig.store.active_tokens(), 1);
    assert!(!session_is_revoked(&rig));
}

#[tokio::test]
async fn the_successor_of_a_grace_reuse_is_theft_when_presented() {
    let rig = Parts::default().rig();
    refresh(&rig, "secret-0").await.unwrap();
    rig.clock.advance(Duration::from_secs(10));
    refresh(&rig, "secret-0").await.unwrap();
    rig.clock.advance(Duration::from_secs(10));

    invalid(&refresh(&rig, "secret-1").await);

    assert!(session_is_revoked(&rig));
    assert!(every_token_is_revoked(&rig));
    invalid(&refresh(&rig, "secret-2").await);
}

#[tokio::test]
async fn a_second_reuse_inside_the_grace_window_is_theft() {
    let rig = Parts::default().rig();
    refresh(&rig, "secret-0").await.unwrap();
    refresh(&rig, "secret-0").await.unwrap();

    invalid(&refresh(&rig, "secret-0").await);

    assert!(session_is_revoked(&rig));
    assert!(every_token_is_revoked(&rig));
    assert_eq!(
        rig.store.session(SESSION_ID).revoked_reason,
        Some(RevocationReason::DoubleGraceUse)
    );
}

#[tokio::test]
async fn a_rotated_token_after_the_grace_window_is_theft_that_revokes_everything() {
    let rig = Parts::default().rig();
    refresh(&rig, "secret-0").await.unwrap();
    rig.clock.advance(Duration::from_secs(61));

    invalid(&refresh(&rig, "secret-0").await);

    assert!(session_is_revoked(&rig));
    assert!(every_token_is_revoked(&rig));
    assert_eq!(
        rig.store.session(SESSION_ID).revoked_reason,
        Some(RevocationReason::GracePeriodExpired)
    );
    let events = rig.audit.events();
    let theft = events.last().unwrap();
    assert_eq!(theft.kind, AuditKind::TokenRefreshReuse);
    assert_eq!(theft.reason, Some("grace_period_expired"));
    assert_eq!(theft.session_id, Some(Uuid::parse(SESSION_ID).unwrap()));
    assert_eq!(theft.client_ip, Some(CLIENT.parse::<IpAddr>().unwrap()));
    assert_eq!(
        theft.subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
}

#[tokio::test]
async fn a_token_that_a_later_rotation_superseded_is_theft() {
    let rig = Parts::default().rig();
    refresh(&rig, "secret-0").await.unwrap();
    rig.clock.advance(Duration::from_secs(5));
    refresh(&rig, "secret-1").await.unwrap();
    rig.clock.advance(Duration::from_secs(5));

    invalid(&refresh(&rig, "secret-0").await);

    assert_eq!(
        rig.store.session(SESSION_ID).revoked_reason,
        Some(RevocationReason::SupersededRotation)
    );
    assert!(every_token_is_revoked(&rig));
}

#[tokio::test]
async fn a_refresh_that_loses_the_race_to_rotate_is_a_reuse_of_the_rotated_token() {
    let mut parts = Parts::default();
    parts.store.lose_rotation_to =
        std::sync::Mutex::new(Some(|tokens: &mut Vec<RefreshToken>, at| {
            tokens[0].rotated_at = Some(at);
            tokens.push(RefreshToken::issue(
                "parallel".to_owned(),
                SESSION_ID.to_owned(),
                USER_ID.to_owned(),
                "digest:parallel".to_owned(),
                after(at, 3_600),
            ));
        }));
    let rig = parts.rig();

    let issued = refresh(&rig, "secret-0").await.unwrap();

    // `secret-1` was generated for the successor of the rotation that lost; it is never stored.
    assert_eq!(issued.refresh_token, "secret-2");
    assert!(
        rig.store
            .tokens
            .lock()
            .unwrap()
            .iter()
            .all(|token| token.token_hash != "digest:secret-1"),
        "the successor of the lost rotation is not stored"
    );
    assert!(rig.store.token("digest:secret-0").grace_used);
    assert!(rig.store.token("digest:parallel").is_rotated());
    assert_eq!(rig.store.active_tokens(), 1);
}

#[tokio::test]
async fn a_refresh_that_loses_the_race_to_a_revocation_is_invalid() {
    let mut parts = Parts::default();
    parts.store.lose_rotation_to =
        std::sync::Mutex::new(Some(|tokens: &mut Vec<RefreshToken>, at| {
            tokens[0].revoked_at = Some(at);
        }));
    let rig = parts.rig();

    invalid(&refresh(&rig, "secret-0").await);
}

#[tokio::test]
async fn a_guard_that_refuses_a_token_that_is_not_rotated_leaves_the_token_invalid() {
    let mut parts = Parts::default();
    parts.store.refuse_rotation = true;
    let rig = parts.rig();

    invalid(&refresh(&rig, "secret-0").await);

    assert!(!rig.store.token("digest:secret-0").is_rotated());
    assert!(!session_is_revoked(&rig));
}

#[tokio::test]
async fn a_reuse_that_loses_the_race_for_the_grace_window_is_theft() {
    let mut parts = Parts::default();
    parts.store.lose_grace = true;
    let rig = parts.rig();
    refresh(&rig, "secret-0").await.unwrap();

    invalid(&refresh(&rig, "secret-0").await);

    assert!(session_is_revoked(&rig));
    assert_eq!(
        rig.store.session(SESSION_ID).revoked_reason,
        Some(RevocationReason::DoubleGraceUse)
    );
}

#[tokio::test]
async fn a_failing_store_or_signer_is_a_failure_and_never_a_token() {
    let cases = [
        (Failing::FindSession, "secret-0", false),
        (Failing::FindToken, "secret-0", false),
        (Failing::MarkRotated, "secret-0", false),
        (Failing::Insert, "secret-0", false),
        (Failing::Supersede, "secret-0", false),
        (Failing::ListTokens, "secret-0", true),
        (Failing::MarkGrace, "secret-0", true),
        (Failing::Revoke, "secret-0", true),
    ];
    for (operation, secret, rotated_before) in cases {
        let mut parts = Parts::default();
        parts.store.failing = None;
        let rig = parts.rig();
        if rotated_before {
            refresh(&rig, secret).await.unwrap();
            if operation == Failing::Revoke {
                rig.clock.advance(Duration::from_secs(61));
            }
        }
        let rig = rig_with(&rig, operation);

        let result = refresh(&rig, secret).await;

        assert!(
            matches!(failure(result), RefreshFailure::Sessions(_)),
            "{operation:?}"
        );
    }
}

#[tokio::test]
async fn a_failed_rotation_leaves_the_token_active_with_no_successor() {
    for operation in [Failing::MarkRotated, Failing::Insert, Failing::Supersede] {
        let rig = rig_with(&Parts::default().rig(), operation);
        let before = rig.store.tokens.lock().unwrap().clone();

        let result = refresh(&rig, "secret-0").await;

        assert!(result.is_err(), "{operation:?}");
        assert_eq!(*rig.store.tokens.lock().unwrap(), before, "{operation:?}");
    }
}

/// The rig with the store of `rig` replaced by one that fails `operation`.
fn rig_with(rig: &Rig, operation: Failing) -> Rig {
    let sessions = rig.store.sessions.lock().unwrap().clone();
    let tokens = rig.store.tokens.lock().unwrap().clone();
    let replaced = Parts {
        store: MemoryStore {
            failing: Some(operation),
            ..MemoryStore::default()
        },
        ..Parts::default()
    }
    .rig();
    *replaced.store.sessions.lock().unwrap() = sessions;
    *replaced.store.tokens.lock().unwrap() = tokens;
    replaced
        .clock
        .advance(rig.now().duration_since(replaced.now()).unwrap());
    replaced
}

#[tokio::test]
async fn a_failing_user_store_or_signer_is_a_failure() {
    let rig = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig();
    assert!(matches!(
        failure(refresh(&rig, "secret-0").await),
        RefreshFailure::Users(_)
    ));

    let rig = Parts {
        issuer: FixedIssuer { failing: true },
        ..Parts::default()
    }
    .rig();
    assert!(matches!(
        failure(refresh(&rig, "secret-0").await),
        RefreshFailure::Signing(_)
    ));
}

#[tokio::test]
async fn a_refresh_that_fails_while_revoking_is_a_failure_and_records_no_theft() {
    let rig = Parts::default().rig();
    refresh(&rig, "secret-0").await.unwrap();
    rig.clock.advance(Duration::from_secs(61));
    let rig = rig_with(&rig, Failing::Revoke);

    let result = refresh(&rig, "secret-0").await;

    assert!(matches!(failure(result), RefreshFailure::Sessions(_)));
    assert!(
        rig.audit
            .events()
            .iter()
            .all(|event| event.kind != AuditKind::TokenRefreshReuse)
    );
}

#[tokio::test]
async fn the_store_double_answers_empty_to_what_a_refresh_does_not_use() {
    let rig = Parts::default().rig();
    let store = &rig.store;
    let now = rig.now();
    let session = store.session(SESSION_ID);

    store.insert_session(&session).await.unwrap();
    assert!(
        !store
            .revoke_session(SESSION_ID, now, RevocationReason::UserInitiated)
            .await
            .unwrap()
    );
    let revoked = store
        .revoke_by_user(USER_ID, None, now, RevocationReason::UserInitiated)
        .await
        .unwrap();
    assert_eq!((revoked.sessions, revoked.refresh_tokens), (0, 0));
    let pending = PendingTwoFactor::begin("p".to_owned(), USER_ID.to_owned(), now);
    store.save_pending_two_factor(&pending).await.unwrap();
    assert!(
        store
            .find_pending_two_factor("p", now)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!store.consume_pending_two_factor("p", now).await.unwrap());
    assert_eq!(
        store.reserve_pending_attempt("p", now, 5).await.unwrap(),
        None
    );
    store.release_pending_attempt("p").await.unwrap();
}

#[test]
fn the_secret_double_matches_its_own_digest() {
    let secrets = CountingSecrets::default();

    assert!(secrets.matches("a", &secrets.digest("a")));
    assert!(!secrets.matches("a", &secrets.digest("b")));
}

#[test]
fn the_url_safe_secrets_count_like_the_others() {
    use user_domain::credential::TokenGenerator as _;

    let secrets = CountingSecrets::default();

    assert_eq!(secrets.generate_url_safe(8), "secret-1");
    assert_eq!(secrets.generate(8), "secret-2");
}

#[tokio::test]
async fn a_store_without_transactions_stores_a_pending_step_whatever_the_password() {
    let store = MemoryStore::default();
    let pending =
        PendingTwoFactor::begin("p".to_owned(), USER_ID.to_owned(), SystemTime::UNIX_EPOCH);

    assert_eq!(
        store
            .save_pending_two_factor_if_password(&pending, "any hash")
            .await,
        Ok(true)
    );
}

/// The stores of the tests keep no password of their own to compare, so what the port does
/// without a check is to store both rows.
#[tokio::test]
async fn a_store_without_a_check_of_its_own_opens_the_session() {
    let rig = Parts::default().rig();
    let session = rig.store.sessions.lock().unwrap()[0].clone();
    let token = rig.store.token("digest:secret-0");

    let opened = rig
        .store
        .open_session(&session, &token, "any-hash", false)
        .await
        .unwrap();

    assert!(opened);
    assert_eq!(rig.store.sessions.lock().unwrap().len(), 2);
    assert_eq!(rig.store.tokens.lock().unwrap().len(), 2);
}
