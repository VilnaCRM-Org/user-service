use std::time::Duration;

use shared_domain::{AuditKind, AuditSubject, Counter, Locale, Uuid};
use test_support::users::record;
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::credential::HashingFailed;
use user_domain::passkey::{
    ChallengeContext, PasskeyError, PasskeyPurpose, PasskeySignUpStoreError,
};

use super::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, MemoryChallenges, Parts, Rig, StartedWith, USER_ID,
    complete, context, start,
};
use super::{
    CompletePasskeySignUp, PasskeySignUpError, PasskeySignUpFailure, StartPasskeySignUp,
    display_name,
};
use crate::command::sign_in::doubles::{FixedIssuer, PlainHasher};
use test_support::users::InMemoryUsers;

fn begin(email: &str, initials: &str, display_name: &str) -> StartPasskeySignUp {
    StartPasskeySignUp {
        email: email.to_owned(),
        initials: initials.to_owned(),
        display_name: display_name.to_owned(),
    }
}

fn after(seconds: u64) -> std::time::SystemTime {
    start().checked_add(Duration::from_secs(seconds)).unwrap()
}

fn ready() -> Rig {
    Parts::default().rig().with_challenge(context())
}

// ---- the first step

#[tokio::test]
async fn the_first_step_stores_a_sign_up_challenge_and_answers_the_options() {
    let rig = Parts::default().rig();

    let started = rig
        .handler
        .start(&begin("  Ann@Example.COM ", "Ann Lee", " Ann "))
        .await
        .unwrap();

    let stored = rig.challenges.only();
    assert_eq!(started.challenge_id, stored.id);
    assert_eq!(started.public_key["challenge"], "Y2hhbGxlbmdl");
    assert_eq!(stored.purpose, PasskeyPurpose::SignUp);
    assert_eq!(stored.created_at, start());
    assert_eq!(stored.expires_at, after(300));
    assert_eq!(
        stored.context,
        ChallengeContext {
            email: Some("ann@example.com".to_owned()),
            initials: Some("Ann Lee".to_owned()),
            display_name: Some("Ann".to_owned()),
            user_id: stored.context.user_id.clone(),
            remember_me: false,
        }
    );
    let asked = rig.verifier.started.lock().unwrap().clone();
    assert_eq!(
        asked,
        vec![StartedWith {
            email: "ann@example.com".to_owned(),
            user_id: stored.context.user_id.unwrap(),
            display_name: "Ann".to_owned(),
            existing: 0,
        }]
    );
}

#[tokio::test]
async fn a_blank_display_name_is_the_initials() {
    let rig = Parts::default().rig();

    rig.handler
        .start(&begin("ann@example.com", "Ann Lee", "   "))
        .await
        .unwrap();

    assert_eq!(
        rig.challenges.only().context.display_name.as_deref(),
        Some("Ann Lee")
    );
    assert_eq!(display_name("", "AB"), "AB");
    assert_eq!(display_name(" x ", "AB"), "x");
}

#[tokio::test]
async fn an_address_that_an_account_owns_is_refused_whatever_its_case() {
    let rig = Parts {
        users: InMemoryUsers::new().with(record(USER_ID, "Ann@Example.com")),
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .start(&begin("ann@example.com", "AB", ""))
        .await
        .unwrap_err();

    assert!(matches!(error, PasskeySignUpError::EmailTaken));
    assert!(rig.challenges.rows.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_first_step_fails_when_a_dependency_does() {
    let users = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig();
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
    let challenges = Parts {
        challenges: MemoryChallenges {
            failing: true,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    }
    .rig();
    let request = begin("ann@example.com", "AB", "");

    assert!(matches!(
        users.handler.start(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Users(_))
    ));
    assert!(matches!(
        verifier.handler.start(&request).await.unwrap_err(),
        PasskeySignUpError::Passkey(PasskeyError::Internal)
    ));
    assert!(matches!(
        options.handler.start(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Options(_))
    ));
    assert!(matches!(
        challenges.handler.start(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Challenges(_))
    ));
}

// ---- the second step

#[tokio::test]
async fn the_confirmation_mail_and_its_link_are_in_the_language_of_the_second_step() {
    for (locale, parameter) in [(Locale::En, "&lang=en"), (Locale::Uk, "&lang=uk")] {
        let rig = ready();

        rig.handler
            .complete(&CompletePasskeySignUp {
                locale,
                ..complete(false, "")
            })
            .await
            .unwrap();

        let kept = rig.store.kept();
        assert_eq!(kept.languages, [locale]);
        assert!(kept.mails[0].1.ends_with(parameter));
    }
}

#[tokio::test]
async fn the_second_step_stores_the_account_the_credential_and_the_session_together() {
    let rig = ready();

    let tokens = rig.handler.complete(&complete(false, "")).await.unwrap();

    let kept = rig.store.kept();
    assert_eq!(kept.calls, 1);
    assert_eq!(kept.email, "ann@example.com");
    assert_eq!(kept.user_id, Some(Uuid::parse(USER_ID).unwrap()));
    assert!(!kept.confirmed);
    assert_eq!(kept.hash, "plain:token-32");
    assert_eq!(kept.password, (false, false));
    assert_eq!(kept.token_hash, "digest:token-32");
    assert_eq!(kept.token_email, "ann@example.com");
    assert_eq!(kept.token_expires_at, Some(after(86_400)));
    assert_eq!(
        kept.mails,
        vec![(
            "ann@example.com".to_owned(),
            "https://app.example.com/confirm-email?token=token-32&lang=en".to_owned(),
            "digest:token-32".to_owned(),
        )]
    );
    assert_eq!(
        kept.outbox,
        vec![(
            "user.events.v1".to_owned(),
            USER_ID.to_owned(),
            "user.registered".to_owned(),
        )]
    );
    assert_eq!(kept.credential_id, CREDENTIAL_ID);
    assert_eq!(kept.credential_user, USER_ID);
    assert_eq!(kept.label, "Passkey");
    assert_eq!(kept.record_user_handle, USER_ID.as_bytes());
    assert_eq!(kept.challenge_id, CHALLENGE_ID);
    assert_eq!(kept.session_user, USER_ID);
    assert!(!kept.session_remember_me);
    assert_eq!(kept.session_created_at, Some(start()));
    assert_eq!(kept.session_expires_at, Some(after(900)));
    assert_eq!(
        kept.session_client,
        Some(("203.0.113.7".to_owned(), "tests".to_owned()))
    );
    assert_eq!(kept.refresh_session, kept.session_id);
    assert_eq!(kept.refresh_hash, "digest:token-32");
    assert_eq!(kept.refresh_expires_at, Some(after(720 * 3_600)));
    assert_eq!(
        tokens.access_token,
        format!("jwt:{USER_ID}:{}", kept.session_id)
    );
    assert_eq!(tokens.refresh_token, "token-32");
    assert_eq!(
        *rig.metrics.0.lock().unwrap(),
        vec![Counter::UsersRegistered]
    );
}

#[tokio::test]
async fn the_credential_gets_the_trimmed_label_and_remember_me_the_long_session() {
    let rig = ready();

    rig.handler
        .complete(&complete(true, "  Work laptop "))
        .await
        .unwrap();

    let kept = rig.store.kept();
    assert_eq!(kept.label, "Work laptop");
    assert!(kept.session_remember_me);
    assert_eq!(kept.session_expires_at, Some(after(720 * 3_600)));
}

#[tokio::test]
async fn the_verifier_gets_the_credential_as_json_text() {
    let rig = ready();

    rig.handler.complete(&complete(false, "")).await.unwrap();

    let verified = rig.verifier.verified.lock().unwrap().clone();
    assert_eq!(verified.len(), 1);
    assert!(verified[0].contains(CREDENTIAL_ID), "{verified:?}");
}

#[tokio::test]
async fn a_successful_sign_up_is_audited_as_a_sign_in() {
    let rig = ready();

    rig.handler.complete(&complete(false, "")).await.unwrap();

    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::SigninSuccess);
    assert_eq!(
        events[0].subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
    assert!(events[0].session_id.is_some());
    assert_eq!(events[0].client_ip, Some("203.0.113.7".parse().unwrap()));
}

#[tokio::test]
async fn a_client_without_an_address_is_audited_without_one() {
    let rig = ready();
    let mut request = complete(false, "");
    request.client.ip_address = String::new();

    rig.handler.complete(&request).await.unwrap();

    assert_eq!(rig.audit.events()[0].client_ip, None);
}

#[tokio::test]
async fn a_challenge_can_be_used_once() {
    let rig = ready();
    rig.handler.complete(&complete(false, "")).await.unwrap();

    let error = rig
        .handler
        .complete(&complete(false, ""))
        .await
        .unwrap_err();

    assert!(matches!(error, PasskeySignUpError::InvalidChallenge));
    assert_eq!(rig.store.kept().calls, 1);
}

#[tokio::test]
async fn an_unknown_or_expired_challenge_is_refused_and_a_claimed_one_stays_claimed() {
    let unknown = Parts::default().rig();
    let expired = ready();
    expired.clock.advance_minutes(5);

    assert!(matches!(
        unknown
            .handler
            .complete(&complete(false, ""))
            .await
            .unwrap_err(),
        PasskeySignUpError::InvalidChallenge
    ));
    assert!(matches!(
        expired
            .handler
            .complete(&complete(false, ""))
            .await
            .unwrap_err(),
        PasskeySignUpError::InvalidChallenge
    ));
}

#[tokio::test]
async fn a_challenge_of_another_purpose_is_not_a_sign_up() {
    let rig = Parts::default().rig();
    let mut other = Rig::sign_up_challenge(context());
    other.purpose = PasskeyPurpose::Authentication;
    rig.challenges.rows.lock().unwrap().push(other);

    let error = rig
        .handler
        .complete(&complete(false, ""))
        .await
        .unwrap_err();

    assert!(matches!(error, PasskeySignUpError::InvalidChallenge));
}

#[tokio::test]
async fn a_challenge_that_lacks_or_garbles_what_the_first_step_stored_is_refused() {
    let contexts = [
        ChallengeContext {
            email: None,
            ..context()
        },
        ChallengeContext {
            initials: None,
            ..context()
        },
        ChallengeContext {
            user_id: None,
            ..context()
        },
        ChallengeContext {
            initials: Some("1 starts with a digit".to_owned()),
            ..context()
        },
        ChallengeContext {
            user_id: Some("not a uuid".to_owned()),
            ..context()
        },
    ];
    for context in contexts {
        let rig = Parts::default().rig().with_challenge(context.clone());

        let error = rig
            .handler
            .complete(&complete(false, ""))
            .await
            .unwrap_err();

        assert!(
            matches!(error, PasskeySignUpError::InvalidChallenge),
            "{context:?}"
        );
        assert_eq!(rig.store.kept().calls, 0);
    }
}

#[tokio::test]
async fn an_address_that_was_taken_in_between_is_refused_before_the_credential_is_checked() {
    let rig = Parts {
        users: InMemoryUsers::new().with(record(
            "00000000-0000-0000-0000-000000000009",
            "ANN@example.com",
        )),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context());

    let error = rig
        .handler
        .complete(&complete(false, ""))
        .await
        .unwrap_err();

    assert!(matches!(error, PasskeySignUpError::EmailTaken));
    assert!(rig.verifier.verified.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_credential_that_does_not_verify_stores_nothing() {
    for failure in [
        PasskeyError::Rejected,
        PasskeyError::BadRequest("Invalid passkey credential payload."),
    ] {
        let rig = Parts {
            verifier: FakeVerifier {
                attestation: Err(failure.clone()),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        }
        .rig()
        .with_challenge(context());

        let error = rig
            .handler
            .complete(&complete(false, ""))
            .await
            .unwrap_err();

        assert!(matches!(error, PasskeySignUpError::Passkey(ref found) if *found == failure));
        assert_eq!(rig.store.kept().calls, 0);
    }
}

#[tokio::test]
async fn the_store_decides_the_conflicts_and_the_failures() {
    let cases = [
        (PasskeySignUpStoreError::DuplicateEmail, "email"),
        (PasskeySignUpStoreError::DuplicateCredential, "credential"),
        (PasskeySignUpStoreError::Unavailable, "failed"),
    ];
    for (answer, name) in cases {
        let rig = Parts {
            answer: Err(answer),
            ..Parts::default()
        }
        .rig()
        .with_challenge(context());

        let error = rig
            .handler
            .complete(&complete(false, ""))
            .await
            .unwrap_err();

        match (name, error) {
            ("email", PasskeySignUpError::EmailTaken)
            | ("credential", PasskeySignUpError::CredentialTaken)
            | ("failed", PasskeySignUpError::Failed(PasskeySignUpFailure::Store(_))) => {}
            (name, other) => panic!("{name}: {other:?}"),
        }
        assert!(rig.metrics.0.lock().unwrap().is_empty());
        assert_eq!(rig.audit.events().len(), 0);
    }
}

#[tokio::test]
async fn a_failing_hasher_signer_challenge_store_or_user_store_is_a_failure() {
    let hasher = Parts {
        hasher: PlainHasher { failing: true },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context());
    let signer = Parts {
        issuer: FixedIssuer { failing: true },
        ..Parts::default()
    }
    .rig()
    .with_challenge(context());
    let users = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context());
    let challenges = Parts {
        challenges: MemoryChallenges {
            failing: true,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    }
    .rig();
    let request = complete(false, "");

    assert!(matches!(
        hasher.handler.complete(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Hashing(HashingFailed { .. }))
    ));
    assert!(matches!(
        signer.handler.complete(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Signing(_))
    ));
    assert!(matches!(
        users.handler.complete(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Users(_))
    ));
    assert!(matches!(
        challenges.handler.complete(&request).await.unwrap_err(),
        PasskeySignUpError::Failed(PasskeySignUpFailure::Challenges(_))
    ));
}

#[tokio::test]
async fn an_event_that_cannot_be_written_is_a_failure() {
    let rig = Parts {
        start: std::time::SystemTime::UNIX_EPOCH
            .checked_sub(Duration::from_secs(10))
            .unwrap(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context());

    let error = rig
        .handler
        .complete(&complete(false, ""))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeySignUpError::Failed(PasskeySignUpFailure::Event(_))
        ),
        "{error:?}"
    );
}

#[test]
fn the_request_and_the_errors_describe_themselves_without_secrets() {
    let request = complete(false, "");

    assert_eq!(
        format!("{request:?}"),
        r#"CompletePasskeySignUp { challenge_id: "challenge-1", client: ClientContext { ip_address: "203.0.113.7", user_agent: "tests" }, .. }"#
    );
    assert_eq!(
        PasskeySignUpError::from(PasskeySignUpStoreError::DuplicateEmail).to_string(),
        "Email is already registered."
    );
    assert_eq!(
        PasskeySignUpError::CredentialTaken.to_string(),
        "Passkey credential is already registered."
    );
    let reached = SignupMailLimitReached {
        scope: MailLimitScope::Everyone,
        retry_after: Duration::from_mins(1),
    };
    assert!(matches!(
        PasskeySignUpError::from(PasskeySignUpStoreError::MailLimit(reached)),
        PasskeySignUpError::MailLimit(kept) if kept == reached
    ));
    assert_eq!(
        PasskeySignUpError::InvalidChallenge.to_string(),
        "Invalid or expired passkey challenge."
    );
    assert_eq!(
        PasskeySignUpError::Failed(PasskeySignUpFailure::Options("x".to_owned())).to_string(),
        "the passkey sign-up failed"
    );
}

#[tokio::test]
async fn the_doubles_answer_the_operations_that_the_sign_up_never_uses() {
    use super::doubles::Counting;

    test_support::exercise::passkey_challenges(&MemoryChallenges::default()).await;
    test_support::exercise::passkey_verifier(&FakeVerifier::default());
    test_support::exercise::metrics(&Counting::default());
}
