use std::sync::Mutex;
use std::time::Duration;

use shared_domain::{AuditEvent, AuditKind, AuditSubject, Uuid};
use test_support::users::{InMemoryUsers, record};
use user_domain::passkey::{ChallengeContext, PasskeyError, PasskeyPurpose};
use user_domain::session::ClientContext;

use super::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, EMAIL, FakeVerifier, MemoryChallenges, MemoryCredentials, Parts,
    USER_ID, complete, context, credential, record_after_sign_in, record_of_credential, start,
    user,
};
use super::{
    PasskeySignInError, PasskeySignInFailure, PasskeySignedIn, StartPasskeySignIn, unknown_subject,
};
use crate::command::sign_in::doubles::{CountingLockout, Failing, FixedIssuer, MemorySessions};
use crate::command::sign_in::{SignInFailure, session::IssuedTokens};

fn user_id() -> Uuid {
    Uuid::parse(USER_ID).unwrap()
}

fn starting(email: &str, remember_me: bool) -> StartPasskeySignIn {
    StartPasskeySignIn {
        email: email.to_owned(),
        remember_me,
    }
}

fn tokens(signed_in: PasskeySignedIn) -> (IssuedTokens, bool) {
    match signed_in {
        PasskeySignedIn::Tokens {
            tokens,
            remember_me,
        } => (tokens, remember_me),
        other @ PasskeySignedIn::TwoFactorPending { .. } => {
            panic!("expected tokens, got {other:?}")
        }
    }
}

fn failure_event(subject: AuditSubject) -> AuditEvent {
    AuditEvent::new(AuditKind::SigninFailure, subject)
        .with_reason("invalid_passkey")
        .with_client_ip("203.0.113.7".parse().unwrap())
}

#[tokio::test]
async fn the_first_step_stores_a_challenge_for_the_account_of_the_address() {
    let rig = Parts::default().rig();

    let started = rig
        .handler
        .start(&starting("  ANN@Example.com ", true))
        .await
        .unwrap();

    let challenge = rig.challenges.only();
    assert_eq!(started.challenge_id, challenge.id);
    assert_eq!(started.public_key["challenge"], "Y2hhbGxlbmdl");
    assert_eq!(
        started.public_key["allowCredentials"],
        serde_json::json!([])
    );
    assert_eq!(challenge.purpose, PasskeyPurpose::Authentication);
    assert_eq!(challenge.created_at, start());
    assert_eq!(challenge.expires_at, start() + Duration::from_mins(5));
    assert_eq!(
        challenge.context,
        ChallengeContext {
            email: Some(EMAIL.to_owned()),
            user_id: Some(USER_ID.to_owned()),
            remember_me: true,
            ..ChallengeContext::default()
        }
    );
}

#[tokio::test]
async fn an_address_without_an_account_gets_the_same_answer_and_a_challenge_without_a_user() {
    let rig = Parts::default().rig();

    let known = rig.handler.start(&starting(EMAIL, false)).await.unwrap();
    let unknown = rig
        .handler
        .start(&starting("nobody@example.com", false))
        .await
        .unwrap();

    assert_eq!(known.public_key, unknown.public_key);
    let rows = rig.challenges.rows.lock().unwrap().clone();
    assert_eq!(rows[0].context.user_id.as_deref(), Some(USER_ID));
    assert_eq!(rows[1].context.user_id, None);
    assert_eq!(rows[1].context.email.as_deref(), Some("nobody@example.com"));
}

#[tokio::test]
async fn two_accounts_that_differ_in_case_only_count_as_none() {
    let rig = Parts {
        users: InMemoryUsers::new().with(user(false)).with(record(
            "00000000-0000-0000-0000-000000000009",
            "ANN@example.com",
        )),
        ..Parts::default()
    }
    .rig();

    rig.handler.start(&starting(EMAIL, false)).await.unwrap();

    assert_eq!(rig.challenges.only().context.user_id, None);
}

#[tokio::test]
async fn the_first_step_fails_with_the_verifier_the_users_and_the_challenges() {
    let verifier = Parts {
        verifier: FakeVerifier {
            start_error: Some(PasskeyError::Internal),
            ..FakeVerifier::default()
        },
        ..Parts::default()
    }
    .rig();
    let options = Parts {
        verifier: FakeVerifier {
            options: "not json".to_owned(),
            ..FakeVerifier::default()
        },
        ..Parts::default()
    }
    .rig();
    let users = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig();
    let challenges = Parts {
        challenges: MemoryChallenges {
            failing: true,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    }
    .rig();

    let request = starting(EMAIL, false);
    assert!(matches!(
        verifier.handler.start(&request).await,
        Err(PasskeySignInError::Passkey(PasskeyError::Internal))
    ));
    assert!(matches!(
        options.handler.start(&request).await,
        Err(PasskeySignInError::Failed(PasskeySignInFailure::Options(_)))
    ));
    assert!(matches!(
        users.handler.start(&request).await,
        Err(PasskeySignInError::Failed(PasskeySignInFailure::Users(_)))
    ));
    assert!(matches!(
        challenges.handler.start(&request).await,
        Err(PasskeySignInError::Failed(
            PasskeySignInFailure::Challenges(_)
        ))
    ));
}

#[tokio::test]
async fn a_valid_assertion_opens_a_session_and_advances_the_credential() {
    let rig = Parts::default().rig().with_challenge(context(false));

    let (issued, remember_me) = tokens(rig.handler.complete(&complete()).await.unwrap());

    let sessions = rig.sessions.sessions.lock().unwrap().clone();
    let [session] = sessions.as_slice() else {
        panic!("expected one session, got {sessions:?}");
    };
    assert!(!remember_me);
    assert_eq!(issued.access_token, format!("jwt:{USER_ID}:{}", session.id));
    assert_eq!(issued.refresh_token, "token-32");
    assert_eq!(session.user_id, USER_ID);
    assert_eq!(session.ip_address, "203.0.113.7");
    assert_eq!(session.user_agent, "tests");
    assert!(!session.remember_me);
    assert_eq!(session.expires_at, start() + Duration::from_mins(15));
    let stored = rig.credentials.only();
    assert_eq!(stored.record, record_after_sign_in());
    assert_eq!(stored.last_used_at, Some(start()));
    assert_eq!(stored.label, "Phone");
    let verified = rig.verifier.verified.lock().unwrap().clone();
    assert_eq!(verified[0].1, record_of_credential());
    assert!(verified[0].0.contains(CREDENTIAL_ID));
    assert_eq!(
        *rig.challenges.deleted.lock().unwrap(),
        [CHALLENGE_ID.to_owned()]
    );
    assert_eq!(
        rig.audit.events(),
        [
            AuditEvent::new(AuditKind::SigninSuccess, AuditSubject::User(user_id()))
                .with_session(Uuid::parse(&session.id).unwrap())
                .with_client_ip("203.0.113.7".parse().unwrap())
        ]
    );
}

#[tokio::test]
async fn the_remember_me_of_the_challenge_decides_the_lifetime_of_the_session() {
    let rig = Parts::default().rig().with_challenge(context(true));

    let (_issued, remember_me) = tokens(rig.handler.complete(&complete()).await.unwrap());

    let sessions = rig.sessions.sessions.lock().unwrap().clone();
    assert!(remember_me);
    assert!(sessions[0].remember_me);
    assert_eq!(sessions[0].expires_at, start() + Duration::from_hours(720));
}

#[tokio::test]
async fn an_account_with_two_factor_authentication_gets_a_pending_step_and_no_session() {
    let rig = Parts {
        users: InMemoryUsers::new().with(user(true)),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(true));

    let signed_in = rig.handler.complete(&complete()).await.unwrap();

    let pending = rig.sessions.pending.lock().unwrap().clone();
    let [step] = pending.as_slice() else {
        panic!("expected one pending step, got {pending:?}");
    };
    assert_eq!(
        signed_in,
        PasskeySignedIn::TwoFactorPending {
            pending_session_id: step.id.clone()
        }
    );
    assert_eq!(step.user_id, USER_ID);
    assert!(step.remember_me);
    assert_eq!(step.expires_at, start() + Duration::from_mins(5));
    assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 0);
    assert_eq!(rig.audit.events().len(), 0);
    assert_eq!(rig.credentials.only().record, record_after_sign_in());
}

#[tokio::test]
async fn a_challenge_serves_one_sign_in_only() {
    let rig = Parts::default().rig().with_challenge(context(false));

    rig.handler.complete(&complete()).await.unwrap();
    let replay = rig.handler.complete(&complete()).await;

    assert!(matches!(replay, Err(PasskeySignInError::InvalidChallenge)));
    assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_unknown_expired_or_foreign_challenge_is_refused_without_an_event() {
    let unknown = Parts::default().rig();
    let expired = Parts::default().rig().with_challenge(context(false));
    expired.clock.advance(Duration::from_mins(5));
    let foreign = Parts::default().rig().with_challenge(context(false));
    foreign.challenges.rows.lock().unwrap()[0].purpose = PasskeyPurpose::SignUp;

    for rig in [unknown, expired, foreign] {
        let outcome = rig.handler.complete(&complete()).await;

        assert!(matches!(outcome, Err(PasskeySignInError::InvalidChallenge)));
        assert_eq!(rig.audit.events().len(), 0);
        assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 0);
    }
}

#[tokio::test]
async fn a_failing_challenge_store_fails_the_sign_in() {
    let rig = Parts {
        challenges: MemoryChallenges {
            failing: true,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    }
    .rig();

    assert!(matches!(
        rig.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(
            PasskeySignInFailure::Challenges(_)
        ))
    ));
}

#[tokio::test]
async fn a_payload_that_is_not_a_credential_is_a_bad_request_without_an_event() {
    let rig = Parts {
        verifier: FakeVerifier {
            credential_id: Err(PasskeyError::BadRequest(
                "Invalid passkey credential payload.",
            )),
            ..FakeVerifier::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::Passkey(PasskeyError::BadRequest(_)))
    ));
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_credential_that_is_unknown_is_refused_with_an_event() {
    let rig = Parts {
        credentials: MemoryCredentials::default(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::InvalidCredential)
    ));
    assert_eq!(rig.audit.events(), [failure_event(unknown_subject(EMAIL))]);
}

#[tokio::test]
async fn a_credential_of_another_account_than_the_challenge_is_refused() {
    let wrong = ChallengeContext {
        user_id: Some("00000000-0000-0000-0000-000000000009".to_owned()),
        ..context(false)
    };
    let none = ChallengeContext {
        user_id: None,
        ..context(false)
    };
    let empty = ChallengeContext {
        user_id: Some(String::new()),
        ..context(false)
    };
    let anonymous = ChallengeContext {
        email: None,
        user_id: None,
        ..context(false)
    };

    for challenge in [wrong, none, empty, anonymous] {
        let rig = Parts::default().rig().with_challenge(challenge);

        let outcome = rig.handler.complete(&complete()).await;

        assert!(matches!(
            outcome,
            Err(PasskeySignInError::InvalidCredential)
        ));
        assert_eq!(rig.audit.events().len(), 1);
        assert_eq!(rig.audit.events()[0].kind, AuditKind::SigninFailure);
        assert_eq!(rig.verifier.verified.lock().unwrap().len(), 0);
        assert_eq!(rig.credentials.only().record, record_of_credential());
    }
}

#[tokio::test]
async fn a_credential_whose_owner_is_gone_is_refused() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::InvalidCredential)
    ));
    assert_eq!(rig.audit.events(), [failure_event(unknown_subject(EMAIL))]);
}

#[tokio::test]
async fn failing_users_and_credential_stores_fail_the_sign_in() {
    let users = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));
    let credentials = Parts {
        credentials: MemoryCredentials {
            failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));
    let usage = Parts {
        credentials: MemoryCredentials {
            rows: Mutex::new(vec![credential()]),
            failing_usage: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    assert!(matches!(
        users.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(PasskeySignInFailure::Users(_)))
    ));
    assert!(matches!(
        credentials.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(
            PasskeySignInFailure::Credentials(_)
        ))
    ));
    assert!(matches!(
        usage.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(
            PasskeySignInFailure::Credentials(_)
        ))
    ));
}

#[tokio::test]
async fn a_locked_account_is_refused_before_the_assertion_is_looked_at() {
    let rig = Parts {
        lockout: CountingLockout::new(0),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::Locked { retry_after }) if retry_after == Duration::from_mins(15)
    ));
    assert_eq!(
        rig.audit.events(),
        [
            AuditEvent::new(AuditKind::Lockout, AuditSubject::User(user_id()))
                .with_client_ip("203.0.113.7".parse().unwrap())
        ]
    );
    assert_eq!(rig.verifier.verified.lock().unwrap().len(), 0);
    assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 0);
    assert_eq!(rig.credentials.only().record, record_of_credential());
}

#[tokio::test]
async fn an_unreachable_lockout_store_refuses_the_sign_in() {
    let rig = Parts {
        lockout: CountingLockout {
            failing: true,
            ..CountingLockout::new(3)
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::Unavailable { retry_after }) if retry_after == Duration::from_secs(5)
    ));
    assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn an_assertion_that_does_not_verify_is_refused_with_an_event_and_no_count() {
    let rig = Parts {
        verifier: FakeVerifier {
            assertion: Err(PasskeyError::Rejected),
            ..FakeVerifier::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::InvalidCredential)
    ));
    assert_eq!(
        rig.audit.events(),
        [failure_event(AuditSubject::User(user_id()))]
    );
    assert_eq!(rig.credentials.only().record, record_of_credential());
    assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn an_assertion_of_the_wrong_kind_or_a_broken_verifier_is_no_failed_sign_in() {
    for error in [
        PasskeyError::BadRequest("Passkey assertion response is required."),
        PasskeyError::Internal,
    ] {
        let rig = Parts {
            verifier: FakeVerifier {
                assertion: Err(error.clone()),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        }
        .rig()
        .with_challenge(context(false));

        let outcome = rig.handler.complete(&complete()).await;

        assert!(matches!(outcome, Err(PasskeySignInError::Passkey(ref found)) if *found == error));
        assert_eq!(rig.audit.events().len(), 0);
    }
}

#[tokio::test]
async fn a_sign_in_that_loses_the_race_for_the_counter_is_refused() {
    let rig = Parts {
        credentials: MemoryCredentials {
            rows: Mutex::new(vec![credential()]),
            lose_race: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(
        outcome,
        Err(PasskeySignInError::InvalidCredential)
    ));
    assert_eq!(
        rig.audit.events(),
        [failure_event(AuditSubject::User(user_id()))]
    );
    assert_eq!(rig.sessions.sessions.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn a_challenge_that_cannot_be_removed_does_not_fail_the_sign_in() {
    let rig = Parts {
        challenges: MemoryChallenges {
            failing_delete: true,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));
    let (recorder, _guard) = test_support::log::LogRecorder::install();

    let outcome = rig.handler.complete(&complete()).await;

    assert!(matches!(outcome, Ok(PasskeySignedIn::Tokens { .. })));
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "Passkey sign-in challenge cleanup failed."
    );
}

#[tokio::test]
async fn a_failing_session_store_signer_or_pending_store_fails_the_sign_in() {
    let sessions = Parts {
        sessions: MemorySessions {
            failing: Some(Failing::Sessions),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));
    let signer = Parts {
        issuer: FixedIssuer { failing: true },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));
    let pending = Parts {
        users: InMemoryUsers::new().with(user(true)),
        sessions: MemorySessions {
            failing: Some(Failing::Pending),
            ..MemorySessions::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    assert!(matches!(
        sessions.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(PasskeySignInFailure::Session(
            SignInFailure::Sessions(_)
        )))
    ));
    assert!(matches!(
        signer.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(PasskeySignInFailure::Session(
            SignInFailure::Signing(_)
        )))
    ));
    assert!(matches!(
        pending.handler.complete(&complete()).await,
        Err(PasskeySignInError::Failed(PasskeySignInFailure::Pending(_)))
    ));
}

#[tokio::test]
async fn a_client_without_an_address_leaves_the_address_out_of_the_event() {
    let rig = Parts::default().rig().with_challenge(context(false));
    let request = super::CompletePasskeySignIn {
        client: ClientContext {
            ip_address: "unknown".to_owned(),
            user_agent: String::new(),
        },
        ..complete()
    };

    rig.handler.complete(&request).await.unwrap();

    assert_eq!(rig.audit.events()[0].client_ip, None);
}

#[test]
fn the_debug_form_of_a_request_shows_no_credential() {
    let text = format!("{:?}", complete());

    assert!(text.contains("challenge_id"));
    assert!(!text.contains(CREDENTIAL_ID));
}

#[test]
fn the_errors_say_what_php_said() {
    assert_eq!(
        PasskeySignInError::InvalidChallenge.to_string(),
        "Invalid or expired passkey challenge."
    );
    assert_eq!(
        PasskeySignInError::InvalidCredential.to_string(),
        "Invalid passkey credential."
    );
    assert_eq!(
        PasskeySignInError::from(PasskeyError::Rejected).to_string(),
        "Invalid passkey credential."
    );
    assert_eq!(
        PasskeySignInError::from(user_domain::lockout::LockoutStoreError {
            retry_after: Duration::from_secs(3)
        })
        .to_string(),
        "the sign-in cannot be decided while the lockout store is unavailable"
    );
}

#[tokio::test]
async fn the_doubles_answer_the_operations_that_the_sign_in_never_uses() {
    use super::doubles::{FakeVerifier, MemoryChallenges, MemoryCredentials};

    test_support::exercise::passkey_challenges(&MemoryChallenges::default()).await;
    test_support::exercise::passkey_credentials(&MemoryCredentials::default()).await;
    test_support::exercise::passkey_verifier(&FakeVerifier::default());
}

#[tokio::test]
async fn a_sign_in_that_a_password_change_overtakes_is_refused() {
    for two_factor in [false, true] {
        let rig = Parts {
            users: InMemoryUsers::new().with(user(two_factor)),
            sessions: MemorySessions {
                failing: Some(Failing::PasswordChanged),
                ..MemorySessions::default()
            },
            ..Parts::default()
        }
        .rig()
        .with_challenge(context(false));

        let refused = rig.handler.complete(&complete()).await;

        assert!(matches!(
            refused,
            Err(PasskeySignInError::CredentialsChanged)
        ));
    }
}
