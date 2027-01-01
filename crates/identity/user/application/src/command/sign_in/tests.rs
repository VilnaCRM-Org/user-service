use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::{AuditKind, AuditSubject, Counter, NormalizedEmail, Uuid};
use test_support::users::record;
use user_domain::session::{RevocationReason, SessionStore as _};
use user_domain::user::{UserRepository as _, normalize_email};

use super::doubles::{
    CountingLockout, EMAIL, Failing, FixedIssuer, FixedTokens, MemorySessions, PASSWORD, Parts,
    PlainHasher, USER_ID, request, user,
};
use super::{SignInError, SignInFailure, SignedIn, unknown_subject};
use crate::command::sign_in::session::IssuedTokens;

fn user_id() -> Uuid {
    Uuid::parse(USER_ID).unwrap()
}

fn tokens(signed_in: SignedIn) -> IssuedTokens {
    match signed_in {
        SignedIn::Tokens(tokens) => tokens,
        other @ SignedIn::TwoFactorPending { .. } => panic!("expected tokens, got {other:?}"),
    }
}

/// The address of the client of [`request`].
fn client_ip() -> IpAddr {
    "203.0.113.7".parse().unwrap()
}

fn after(time: SystemTime, seconds: u64) -> SystemTime {
    time.checked_add(Duration::from_secs(seconds)).unwrap()
}

#[tokio::test]
async fn the_right_credentials_open_a_session_and_answer_with_tokens() {
    let rig = Parts::default().rig();

    let issued = tokens(
        rig.handler
            .sign_in(&request(EMAIL, PASSWORD, false))
            .await
            .unwrap(),
    );

    let sessions = rig.sessions.sessions.lock().unwrap().clone();
    let [session] = sessions.as_slice() else {
        panic!("expected one session, got {sessions:?}");
    };
    assert_eq!(issued.access_token, format!("jwt:{USER_ID}:{}", session.id));
    assert_eq!(issued.refresh_token, "token-32");
    assert_eq!(session.user_id, USER_ID);
    assert_eq!(session.ip_address, "203.0.113.7");
    assert_eq!(session.user_agent, "tests");
    assert!(!session.remember_me);
    assert_eq!(session.created_at, rig.now());
    assert_eq!(session.expires_at, after(rig.now(), 900));
    let stored = rig.sessions.tokens.lock().unwrap().clone();
    let [token] = stored.as_slice() else {
        panic!("expected one token, got {stored:?}");
    };
    assert_eq!(token.token_hash, "digest:token-32");
    assert_eq!(token.session_id, session.id);
    assert_eq!(token.user_id, USER_ID);
    assert_eq!(token.expires_at, after(rig.now(), 2_592_000));
}

#[tokio::test]
async fn remember_me_opens_a_session_of_thirty_days() {
    let rig = Parts::default().rig();

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, true))
        .await
        .unwrap();

    let sessions = rig.sessions.sessions.lock().unwrap().clone();
    assert!(sessions[0].remember_me);
    assert_eq!(sessions[0].expires_at, after(rig.now(), 2_592_000));
}

#[tokio::test]
async fn the_address_is_trimmed_and_compared_without_case() {
    let rig = Parts::default().rig();

    let signed_in = rig
        .handler
        .sign_in(&request("  USER@Example.COM ", PASSWORD, false))
        .await
        .unwrap();

    assert!(matches!(signed_in, SignedIn::Tokens(_)));
}

#[tokio::test]
async fn a_success_is_audited_with_the_user_the_session_and_the_address() {
    let rig = Parts::default().rig();

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    let events = rig.audit.events();
    let [event] = events.as_slice() else {
        panic!("expected one event, got {events:?}");
    };
    assert_eq!(event.kind, AuditKind::SigninSuccess);
    assert_eq!(event.subject, AuditSubject::User(user_id()));
    assert_eq!(
        event.session_id.map(|id| id.to_string()),
        rig.sessions
            .sessions
            .lock()
            .unwrap()
            .first()
            .map(|session| session.id.clone())
    );
    assert_eq!(event.client_ip, Some(client_ip()));
}

#[tokio::test]
async fn a_success_forgets_the_failures() {
    let rig = Parts::default().rig();
    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();
    assert_eq!(rig.lockout.count(), 1);

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    assert_eq!(rig.lockout.count(), 0);
}

#[tokio::test]
async fn a_wrong_password_counts_as_a_failure_and_opens_nothing() {
    let rig = Parts::default().rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::InvalidCredentials));
    assert_eq!(rig.lockout.count(), 1);
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert!(rig.sessions.tokens.lock().unwrap().is_empty());
    let events = rig.audit.events();
    let [event] = events.as_slice() else {
        panic!("expected one event, got {events:?}");
    };
    assert_eq!(event.kind, AuditKind::SigninFailure);
    assert_eq!(event.subject, AuditSubject::User(user_id()));
    assert_eq!(event.reason, Some("invalid_credentials"));
    assert_eq!(event.client_ip, Some(client_ip()));
}

#[tokio::test]
async fn an_unknown_address_is_a_failure_that_names_the_address() {
    let rig = Parts::default().rig();

    let error = rig
        .handler
        .sign_in(&request("nobody@example.com", PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::InvalidCredentials));
    assert_eq!(rig.lockout.count(), 1);
    let events = rig.audit.events();
    assert_eq!(
        events[0].subject,
        AuditSubject::UnknownAccount(NormalizedEmail::parse("nobody@example.com").unwrap())
    );
}

#[tokio::test]
async fn the_failure_that_reaches_the_limit_answers_locked() {
    let rig = Parts::default().rig();
    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();
    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Locked { retry_after } if retry_after == Duration::from_mins(15)
    ));
    let events = rig.audit.events();
    let lines: Vec<_> = events
        .iter()
        .map(|event| (event.kind, event.client_ip))
        .collect();
    let client = Some(client_ip());
    assert_eq!(
        lines,
        [
            (AuditKind::SigninFailure, client),
            (AuditKind::SigninFailure, client),
            (AuditKind::SigninFailure, client),
            (AuditKind::Lockout, client)
        ]
    );
    assert_eq!(rig.metrics.count(Counter::AccountLockouts), 1);
}

#[tokio::test]
async fn a_locked_account_refuses_even_the_right_password_and_counts_nothing() {
    let rig = Parts {
        lockout: CountingLockout::new(0),
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::Locked { .. }));
    assert_eq!(rig.lockout.count(), 0);
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::Lockout);
    assert_eq!(rig.metrics.count(Counter::AccountLockouts), 0);
}

#[tokio::test]
async fn a_lock_set_during_the_verification_refuses_the_right_password_and_keeps_the_lock() {
    let rig = Parts {
        lockout: CountingLockout {
            locked_from_read: Some(2),
            ..CountingLockout::new(5)
        },
        ..Parts::default()
    }
    .rig();
    *rig.lockout.failures.lock().unwrap() = 1;

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::Locked { .. }));
    assert_eq!(rig.lockout.count(), 1, "the lock must not be cleared");
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    let events = rig.audit.events();
    assert_eq!(events.last().unwrap().kind, AuditKind::Lockout);
    assert_eq!(rig.metrics.count(Counter::AccountLockouts), 0);
}

#[tokio::test]
async fn a_lock_set_during_the_verification_answers_locked_to_a_wrong_password_too() {
    let rig = Parts {
        lockout: CountingLockout {
            locked_from_read: Some(2),
            ..CountingLockout::new(5)
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::Locked { .. }));
    assert_eq!(rig.lockout.count(), 0);
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::Lockout);
}

#[tokio::test]
async fn an_account_with_two_factor_gets_a_pending_step_and_no_tokens() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new()
            .with(user(true, &format!("plain:{PASSWORD}"))),
        ..Parts::default()
    }
    .rig();

    let signed_in = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, true))
        .await
        .unwrap();

    let SignedIn::TwoFactorPending { pending_session_id } = signed_in else {
        panic!("expected a pending step, got {signed_in:?}");
    };
    let pending = rig.sessions.pending.lock().unwrap().clone();
    let [step] = pending.as_slice() else {
        panic!("expected one step, got {pending:?}");
    };
    assert_eq!(step.id, pending_session_id);
    assert_eq!(step.user_id, USER_ID);
    assert!(step.remember_me);
    assert_eq!(step.created_at, rig.now());
    assert_eq!(step.expires_at, after(rig.now(), 300));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert!(rig.sessions.tokens.lock().unwrap().is_empty());
    assert_eq!(rig.audit.events(), []);
    assert_eq!(rig.lockout.count(), 0);
}

#[tokio::test]
async fn a_pending_step_without_remember_me_does_not_remember() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new()
            .with(user(true, &format!("plain:{PASSWORD}"))),
        ..Parts::default()
    }
    .rig();

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    assert!(!rig.sessions.pending.lock().unwrap()[0].remember_me);
}

#[tokio::test]
async fn a_hash_in_an_old_form_is_replaced_after_a_successful_sign_in() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new()
            .with(user(false, &format!("legacy:{PASSWORD}"))),
        ..Parts::default()
    }
    .rig();

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.password_hash(), format!("plain:{PASSWORD}"));
}

#[tokio::test]
async fn a_current_hash_is_left_alone() {
    let rig = Parts::default().rig();

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.password_hash(), format!("plain:{PASSWORD}"));
}

#[tokio::test]
async fn an_address_that_differs_from_the_stored_one_in_case_is_found() {
    let mut mixed = user(false, &format!("plain:{PASSWORD}"));
    mixed.email = "User@Example.com".to_owned();
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new().with(mixed),
        ..Parts::default()
    }
    .rig();

    let signed_in = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    assert!(matches!(signed_in, SignedIn::Tokens(_)));
}

#[tokio::test]
async fn two_accounts_that_differ_in_case_only_are_no_account() {
    let mut first = user(false, &format!("plain:{PASSWORD}"));
    first.email = "User@example.com".to_owned();
    let mut second = record("018dd6ba-e901-7a8c-b27d-65d122caca6c", "USER@example.com");
    second.password_hash = format!("plain:{PASSWORD}");
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new()
            .with(first)
            .with(second),
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::InvalidCredentials));
}

#[tokio::test]
async fn an_unavailable_lockout_store_refuses_the_sign_in() {
    let rig = Parts {
        lockout: CountingLockout {
            failing: true,
            ..CountingLockout::new(3)
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Unavailable { retry_after } if retry_after == Duration::from_secs(5)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failing_user_store_is_a_failure() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Users(_))
    ));
}

#[test]
fn a_hasher_with_a_full_queue_refuses_the_sign_in_with_a_retry_hint() {
    let error = SignInError::from(user_domain::credential::HashingFailed::busy());

    assert!(matches!(
        error,
        SignInError::Unavailable { retry_after } if retry_after == Duration::from_secs(1)
    ));
}

#[tokio::test]
async fn a_failing_hasher_is_a_failure() {
    let rig = Parts {
        hasher: PlainHasher { failing: true },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Hashing(_))
    ));
}

#[tokio::test]
async fn a_failing_refresh_token_store_opens_no_session() {
    let rig = Parts {
        sessions: MemorySessions {
            failing: Some(Failing::Tokens),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Sessions(_))
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failing_session_store_is_a_failure() {
    let rig = Parts {
        sessions: MemorySessions {
            failing: Some(Failing::Sessions),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Sessions(_))
    ));
    assert_eq!(rig.audit.events(), []);
}

#[tokio::test]
async fn a_failing_pending_store_is_a_failure() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new()
            .with(user(true, &format!("plain:{PASSWORD}"))),
        sessions: MemorySessions {
            failing: Some(Failing::Pending),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Sessions(_))
    ));
}

#[tokio::test]
async fn a_password_that_changed_after_it_was_verified_opens_no_session_and_looks_like_a_wrong_one()
{
    let rig = Parts {
        sessions: MemorySessions {
            failing: Some(Failing::PasswordChanged),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::InvalidCredentials));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_password_that_changed_after_it_was_verified_starts_no_second_step() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new()
            .with(user(true, &format!("plain:{PASSWORD}"))),
        sessions: MemorySessions {
            failing: Some(Failing::PasswordChanged),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::InvalidCredentials));
    assert!(rig.sessions.pending.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_signer_that_fails_is_a_failure() {
    let rig = Parts {
        issuer: FixedIssuer { failing: true },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Signing(_))
    ));
    assert_eq!(rig.audit.events(), []);
}

#[tokio::test]
async fn an_address_that_is_not_an_ip_is_left_out_of_the_event() {
    let rig = Parts::default().rig();
    let mut input = request(EMAIL, "wrong", false);
    input.client.ip_address = "not-an-ip".to_owned();

    rig.handler.sign_in(&input).await.unwrap_err();

    assert_eq!(rig.audit.events()[0].client_ip, None);
}

#[test]
fn text_that_is_not_an_address_is_nobody() {
    assert_eq!(unknown_subject("not an address"), AuditSubject::Anonymous);
    assert_eq!(
        unknown_subject("A@b.co"),
        AuditSubject::UnknownAccount(NormalizedEmail::parse("a@b.co").unwrap())
    );
    assert_eq!(normalize_email(" A@B.co "), "a@b.co");
}

#[test]
fn the_debug_output_hides_the_secrets() {
    let shown = format!("{:?}", request(EMAIL, PASSWORD, false));
    let tokens = format!(
        "{:?}",
        IssuedTokens {
            access_token: "access-secret".to_owned(),
            refresh_token: "refresh-secret".to_owned(),
        }
    );

    assert!(!shown.contains(PASSWORD));
    assert!(!shown.contains(EMAIL));
    assert!(!tokens.contains("secret"));
}

#[tokio::test]
async fn the_store_double_answers_empty_to_what_a_sign_in_does_not_use() {
    let store = MemorySessions::default();
    let now = SystemTime::UNIX_EPOCH;

    assert!(store.find_session("s", now).await.unwrap().is_none());
    assert!(
        !store
            .revoke_session("s", now, RevocationReason::UserInitiated)
            .await
            .unwrap()
    );
    store
        .revoke_session_and_tokens("s", now, RevocationReason::UserInitiated)
        .await
        .unwrap();
    assert_eq!(
        store
            .revoke_by_user("u", None, now, RevocationReason::UserInitiated)
            .await
            .unwrap()
            .sessions,
        0
    );
    assert!(store.find_refresh_token("h", now).await.unwrap().is_none());
    assert_eq!(store.refresh_tokens_of_session("s").await.unwrap().len(), 0);
    assert!(!store.mark_rotated_if_active("h", now).await.unwrap());
    assert!(
        !store
            .rotate_refresh_token(
                "h",
                &user_domain::session::RefreshToken::issue(
                    "t".to_owned(),
                    "s".to_owned(),
                    "u".to_owned(),
                    "g".to_owned(),
                    now
                ),
                now,
            )
            .await
            .unwrap()
    );
    assert!(
        !store
            .mark_grace_used_if_eligible("h", now, now)
            .await
            .unwrap()
    );
    assert_eq!(store.supersede_active("s", "t", now).await.unwrap(), 0);
    assert!(
        store
            .find_pending_two_factor("p", now)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!store.consume_pending_two_factor("p", now).await.unwrap());
    assert!(
        store
            .reserve_pending_attempt("p", now, 5)
            .await
            .unwrap()
            .is_none()
    );
    store.release_pending_attempt("p").await.unwrap();
}

#[test]
fn the_doubles_of_the_ports_answer_as_their_names_say() {
    use std::time::Duration;
    use user_domain::access_token::AccessTokenIssuer as _;
    use user_domain::credential::{TokenGenerator as _, TokenHash as _};

    assert_eq!(FixedTokens.generate(4), "token-4");
    assert!(FixedTokens.matches("a", "digest:a"));
    assert!(!FixedTokens.matches("a", "digest:b"));
    assert_eq!(
        FixedIssuer { failing: false }
            .issue_service("client", "token", &["email"], Duration::from_secs(60))
            .unwrap(),
        "service:client:token"
    );
}

#[test]
fn the_counting_metrics_accept_every_kind_of_measurement() {
    test_support::exercise::metrics(&super::doubles::CountedMetrics::default());
}

#[tokio::test]
async fn an_unknown_address_is_checked_against_the_dummy_hash_of_the_ports() {
    let rig = Parts {
        dummy_hash: super::doubles::UNVERIFIABLE_HASH.to_owned(),
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .sign_in(&request("nobody@example.com", PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SignInError::Failed(SignInFailure::Hashing(_))
    ));
}

const DUMMY: &str = "plain:user-auth-dummy-password";
const FLOOR: Duration = Duration::from_secs(2);

/// A rig that records the hashes it checks and the waits it is asked for, with an account holding
/// `account_hash`, the timing floor `floor` and `spent` as the time that the hashing took.
fn recording_rig(
    floor: Option<Duration>,
    spent: Duration,
    account_hash: &str,
) -> (super::doubles::Rig, Arc<super::doubles::RecordingHasher>) {
    let hasher = Arc::new(super::doubles::RecordingHasher::default());
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new().with(user(false, account_hash)),
        passwords: Some(Arc::<super::doubles::RecordingHasher>::clone(&hasher)),
        timing_floor: floor,
        spent,
        ..Parts::default()
    }
    .rig();
    (rig, hasher)
}

#[tokio::test]
async fn an_unknown_address_checks_the_dummy_and_waits_out_the_rest_of_the_floor() {
    let (rig, hasher) = recording_rig(
        Some(FLOOR),
        Duration::from_millis(500),
        &format!("plain:{PASSWORD}"),
    );

    let error = rig
        .handler
        .sign_in(&request("nobody@example.com", PASSWORD, false))
        .await
        .unwrap_err();

    assert!(matches!(error, SignInError::InvalidCredentials));
    assert_eq!(hasher.checked(), [DUMMY]);
    assert_eq!(rig.delay.slept(), [Duration::from_millis(1_500)]);
}

#[tokio::test]
async fn a_wrong_password_of_an_argon_account_only_waits_out_the_rest_of_the_floor() {
    let account = format!("plain:{PASSWORD}");
    let (rig, hasher) = recording_rig(Some(FLOOR), Duration::from_millis(26), &account);

    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    assert_eq!(hasher.checked(), [account.as_str()]);
    assert_eq!(rig.delay.slept(), [Duration::from_millis(1_974)]);
}

#[tokio::test]
async fn a_wrong_password_of_a_bcrypt_account_checks_the_argon_dummy_and_never_waits() {
    let (rig, hasher) = recording_rig(Some(FLOOR), Duration::ZERO, "$2y$15$stored-by-php");

    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    assert_eq!(hasher.checked(), ["$2y$15$stored-by-php", DUMMY]);
    assert_eq!(rig.delay.slept().len(), 0);
}

#[tokio::test]
async fn a_refusal_that_already_took_the_floor_does_not_wait() {
    let (rig, _hasher) = recording_rig(Some(FLOOR), FLOOR, &format!("plain:{PASSWORD}"));

    rig.handler
        .sign_in(&request("nobody@example.com", PASSWORD, false))
        .await
        .unwrap_err();

    assert_eq!(rig.delay.slept().len(), 0);
}

#[tokio::test]
async fn with_the_floor_off_an_unknown_address_costs_the_argon_dummy_only() {
    let (rig, hasher) = recording_rig(None, Duration::ZERO, &format!("plain:{PASSWORD}"));

    rig.handler
        .sign_in(&request("nobody@example.com", PASSWORD, false))
        .await
        .unwrap_err();
    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();

    assert_eq!(hasher.checked(), [DUMMY, "plain:Passw0rd!"]);
    assert_eq!(rig.delay.slept().len(), 0);
}

#[tokio::test]
async fn a_correct_password_neither_checks_a_dummy_nor_waits() {
    let account = format!("plain:{PASSWORD}");
    let (rig, hasher) = recording_rig(Some(FLOOR), Duration::ZERO, &account);

    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    assert_eq!(hasher.checked(), [account.as_str()]);
    assert_eq!(rig.delay.slept().len(), 0);
}

#[tokio::test]
async fn the_delay_of_the_process_reads_a_monotonic_clock_and_sleeps() {
    use super::{Delay as _, TokioDelay};

    let delay = TokioDelay;
    let before = delay.now();

    delay.sleep(Duration::from_millis(2)).await;

    assert!(delay.now().duration_since(before) >= Duration::from_millis(2));
}

#[tokio::test]
async fn the_lockout_is_asked_about_the_address_of_the_client() {
    let rig = Parts::default().rig();

    rig.handler
        .sign_in(&request(EMAIL, "wrong", false))
        .await
        .unwrap_err();
    rig.handler
        .sign_in(&request(EMAIL, PASSWORD, false))
        .await
        .unwrap();

    assert!(
        rig.lockout
            .clients()
            .iter()
            .all(|client| client == "203.0.113.7")
    );
    assert_eq!(rig.lockout.clients().len(), 6);
}

#[tokio::test]
async fn the_recording_hasher_hashes_and_judges_rehashing_as_the_plain_one_does() {
    use user_domain::credential::PasswordHasher as _;

    let hasher = super::doubles::RecordingHasher::default();

    assert_eq!(hasher.hash("secret").await.unwrap(), "plain:secret");
    assert!(hasher.needs_rehash("legacy:secret"));
    assert!(!hasher.needs_rehash("plain:secret"));
    assert_eq!(hasher.checked(), Vec::<String>::new());
}
