use crate::audit::doubles::assert_refused;
use shared_domain::{AuditKind, AuditSubject, Clock as _, Uuid};
use std::time::Duration;

use user_domain::passkey::{PasskeyCredential, PasskeyError, PasskeyPurpose};

use super::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, Failing, FakeVerifier, MemoryChallenges, MemoryCredentials, Parts,
    RecordedEvents, Rig, USER_ID, challenge, complete, record, service, signed_in, start,
};
use super::{PasskeyRegistrationError, PasskeyRegistrationFailure};
use crate::command::passkey_sign_up::doubles::StartedWith;
use crate::command::two_factor::doubles::{CLIENT, MemoryStore};
use crate::step_up::StepUpError;
use crate::step_up::doubles::step_up;
use test_support::users::{InMemoryUsers, record as user_record};
use user_domain::user::UserRecord;

const OTHER_USER: &str = "00000000-0000-0000-0000-000000000009";

fn ready() -> Rig {
    Parts::default().rig().with_challenge(USER_ID)
}

fn stored_credential(user_id: &str, credential_id: &str) -> PasskeyCredential {
    let mut stored = record();
    credential_id.clone_into(&mut stored.credential_id);
    PasskeyCredential::register("row".to_owned(), user_id.to_owned(), stored, "Old", start())
}

// ---- the first step

#[tokio::test]
async fn the_first_step_stores_a_registration_challenge_bound_to_the_user() {
    let rig = Parts::default().rig();

    let started = rig
        .handler
        .start(Some(&signed_in(USER_ID)), CLIENT)
        .await
        .unwrap();

    let stored = rig.challenges.only();
    assert_eq!(started.challenge_id, stored.id);
    assert_eq!(started.public_key["challenge"], "Y2hhbGxlbmdl");
    assert_eq!(stored.purpose, PasskeyPurpose::Registration);
    assert_eq!(
        stored.expires_at,
        stored.created_at + Duration::from_mins(5)
    );
    assert_eq!(stored.context.user_id.as_deref(), Some(USER_ID));
    assert_eq!(stored.context.email.as_deref(), Some("ann@example.com"));
    assert_eq!(stored.context.display_name.as_deref(), Some("AB"));
    assert_eq!(stored.context.initials, None);
}

#[tokio::test]
async fn the_first_step_needs_a_recent_sign_in_and_stores_nothing_without_it() {
    for session_age in [Some(Duration::from_secs(301)), None] {
        let rig = Parts {
            step_up: step_up(session_age, MemoryStore::default(), false),
            ..Parts::default()
        }
        .rig();

        let error = rig
            .handler
            .start(Some(&signed_in(USER_ID)), CLIENT)
            .await
            .unwrap_err();

        assert!(
            matches!(
                error,
                PasskeyRegistrationError::StepUp(StepUpError::ReauthenticationRequired)
            ),
            "{error:?}"
        );
        assert_eq!(rig.challenges.len(), 0);
        assert!(rig.verifier.started.lock().unwrap().is_empty());
        assert_refused(&rig.audit, "reauthentication_required");
    }
}

#[tokio::test]
async fn a_failing_session_store_fails_the_first_step() {
    let rig = Parts {
        step_up: step_up(Some(Duration::from_secs(10)), MemoryStore::default(), true),
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .start(Some(&signed_in(USER_ID)), CLIENT)
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyRegistrationError::StepUp(StepUpError::Failed(_))
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn the_options_name_the_account_and_exclude_its_credentials() {
    let parts = Parts::default();
    parts.credentials.rows.lock().unwrap().extend([
        stored_credential(USER_ID, "one"),
        stored_credential(USER_ID, "two"),
        stored_credential(OTHER_USER, "three"),
    ]);
    let rig = parts.rig();

    rig.handler
        .start(Some(&signed_in(USER_ID)), CLIENT)
        .await
        .unwrap();

    assert_eq!(
        *rig.verifier.started.lock().unwrap(),
        [StartedWith {
            email: "ann@example.com".to_owned(),
            user_id: USER_ID.to_owned(),
            display_name: "AB".to_owned(),
            existing: 2,
        }]
    );
}

#[tokio::test]
async fn the_first_step_refuses_a_caller_without_the_user_role() {
    let rig = Parts::default().rig();

    for caller in [None, Some(&service())] {
        let error = rig.handler.start(caller, CLIENT).await.unwrap_err();
        assert!(
            matches!(error, PasskeyRegistrationError::Forbidden),
            "{error:?}"
        );
    }
    assert_eq!(rig.challenges.len(), 0);
}

#[tokio::test]
async fn the_first_step_wants_an_account_behind_the_token() {
    let rig = Parts::default().rig();

    let error = rig
        .handler
        .start(Some(&signed_in(OTHER_USER)), CLIENT)
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::Unauthenticated),
        "{error:?}"
    );
}

#[tokio::test]
async fn the_first_step_reports_failing_stores_and_verifiers() {
    let users = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    };
    let challenges = Parts {
        challenges: MemoryChallenges {
            failing: Failing::Everything,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    };
    let credentials = Parts {
        credentials: MemoryCredentials {
            failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    };
    for parts in [users, challenges, credentials] {
        let error = parts
            .rig()
            .handler
            .start(Some(&signed_in(USER_ID)), CLIENT)
            .await
            .unwrap_err();
        assert!(
            matches!(error, PasskeyRegistrationError::Failed(_)),
            "{error:?}"
        );
    }
}

#[tokio::test]
async fn a_verifier_that_cannot_build_the_options_fails_the_first_step() {
    let rig = Parts {
        verifier: FakeVerifier {
            start_error: Some(PasskeyError::Internal),
            ..FakeVerifier::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .start(Some(&signed_in(USER_ID)), CLIENT)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        PasskeyRegistrationError::Passkey(PasskeyError::Internal)
    ));
    assert_eq!(rig.challenges.len(), 0);
}

#[tokio::test]
async fn options_that_are_not_json_fail_the_first_step() {
    let rig = Parts {
        verifier: FakeVerifier {
            options: "not json".to_owned(),
            ..FakeVerifier::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = rig
        .handler
        .start(Some(&signed_in(USER_ID)), CLIENT)
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Options(_))
        ),
        "{error:?}"
    );
}

fn unconfirmed() -> Parts {
    Parts {
        users: InMemoryUsers::new().with(UserRecord {
            confirmed: false,
            ..user_record(USER_ID, "ann@example.com")
        }),
        ..Parts::default()
    }
}

#[tokio::test]
async fn the_first_step_refuses_an_unconfirmed_account_and_stores_nothing() {
    let rig = unconfirmed().rig();

    let error = rig
        .handler
        .start(Some(&signed_in(USER_ID)), CLIENT)
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::AccountUnconfirmed),
        "{error:?}"
    );
    assert_eq!(rig.challenges.len(), 0);
    assert!(rig.verifier.started.lock().unwrap().is_empty());
}

// ---- the second step

#[tokio::test]
async fn the_second_step_refuses_an_unconfirmed_account_and_keeps_the_challenge() {
    let rig = unconfirmed().rig().with_challenge(USER_ID);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::AccountUnconfirmed),
        "{error:?}"
    );
    assert_eq!(rig.credentials.all().len(), 0);
    assert_eq!(rig.challenges.len(), 1);
    assert_eq!(rig.events.all().len(), 0);
}

#[tokio::test]
async fn the_second_step_wants_an_account_behind_the_token() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(USER_ID);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::Unauthenticated),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_failing_user_store_fails_the_second_step() {
    let rig = Parts {
        users: InMemoryUsers::failing(),
        ..Parts::default()
    }
    .rig()
    .with_challenge(USER_ID);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::Failed(_)),
        "{error:?}"
    );
}

#[tokio::test]
async fn the_second_step_stores_the_credential_and_removes_the_challenge() {
    let rig = ready();

    let id = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete("  Laptop "))
        .await
        .unwrap();

    assert_eq!(id, CREDENTIAL_ID);
    let stored = rig.credentials.all();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].user_id, USER_ID);
    assert_eq!(stored[0].label, "Laptop");
    assert_eq!(stored[0].record.credential_id, CREDENTIAL_ID);
    assert_eq!(stored[0].created_at, rig.clock.now());
    assert_eq!(rig.challenges.len(), 0);
}

#[tokio::test]
async fn a_registration_is_audited_and_announced_to_the_owner() {
    let rig = ready();

    rig.handler
        .complete(Some(&signed_in(USER_ID)), &complete("Laptop"))
        .await
        .unwrap();

    let audited = rig.audit.events();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].kind, AuditKind::PasskeyRegistered);
    assert_eq!(
        audited[0].subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
    assert_eq!(audited[0].client_ip, Some(CLIENT.parse().unwrap()));
    let messages = rig.events.all();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].topic, "user.events.v1");
    assert_eq!(messages[0].event_type, "user.passkey_registered");
    let payload: serde_json::Value = serde_json::from_str(&messages[0].payload).unwrap();
    assert_eq!(payload["data"], serde_json::json!({ "userId": USER_ID }));
    assert!(!messages[0].payload.contains(CREDENTIAL_ID));
}

#[tokio::test]
async fn a_failed_registration_writes_no_audit_line_and_no_event() {
    let rig = Parts {
        credentials: MemoryCredentials {
            failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(USER_ID);

    rig.handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert_eq!(rig.audit.events(), []);
    assert_eq!(rig.events.all(), []);
}

#[tokio::test]
async fn an_outbox_that_refuses_the_event_fails_the_registration() {
    let rig = Parts {
        events: RecordedEvents {
            failing: true,
            ..RecordedEvents::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(USER_ID);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Events(_))
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_time_that_the_envelope_cannot_write_fails_the_announcement() {
    let century = Duration::from_hours(876_600);
    let rig = Parts::default()
        .rig()
        .with_challenge_lasting(USER_ID, century.saturating_mul(100));
    rig.clock.advance(century.saturating_mul(90));

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyRegistrationError::Failed(PasskeyRegistrationFailure::Events(_))
        ),
        "{error:?}"
    );
    assert_eq!(rig.events.all(), []);
}

#[tokio::test]
async fn a_subject_that_is_not_an_identifier_names_no_account() {
    let rig = Parts::default().rig().with_challenge("not-a-uuid");

    let error = rig
        .handler
        .complete(Some(&signed_in("not-a-uuid")), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::Unauthenticated),
        "{error:?}"
    );
    assert_eq!(rig.credentials.all().len(), 0);
}

#[tokio::test]
async fn a_blank_label_is_the_default_one() {
    let rig = ready();

    rig.handler
        .complete(Some(&signed_in(USER_ID)), &complete("   "))
        .await
        .unwrap();

    assert_eq!(rig.credentials.all()[0].label, "Passkey");
}

#[tokio::test]
async fn the_second_step_refuses_a_caller_without_the_user_role_or_a_subject() {
    let rig = ready();
    let nobody = signed_in("");

    for caller in [None, Some(&service())] {
        let error = rig
            .handler
            .complete(caller, &complete(""))
            .await
            .unwrap_err();
        assert!(
            matches!(error, PasskeyRegistrationError::Forbidden),
            "{error:?}"
        );
    }
    let error = rig
        .handler
        .complete(Some(&nobody), &complete(""))
        .await
        .unwrap_err();
    assert!(
        matches!(error, PasskeyRegistrationError::Unauthenticated),
        "{error:?}"
    );
    assert_eq!(rig.challenges.len(), 1);
}

#[tokio::test]
async fn the_challenge_of_another_user_is_not_usable() {
    let rig = Parts::default().rig().with_challenge(OTHER_USER);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::InvalidChallenge),
        "{error:?}"
    );
    assert_eq!(rig.credentials.all().len(), 0);
}

#[tokio::test]
async fn an_unknown_claimed_or_expired_challenge_is_not_usable() {
    let rig = ready();
    let caller = signed_in(USER_ID);
    let unknown = super::CompletePasskeyRegistration {
        challenge_id: "unknown".to_owned(),
        ..complete("")
    };
    let error = rig
        .handler
        .complete(Some(&caller), &unknown)
        .await
        .unwrap_err();
    assert!(matches!(error, PasskeyRegistrationError::InvalidChallenge));

    rig.handler
        .complete(Some(&caller), &complete(""))
        .await
        .unwrap();
    let replay = rig
        .handler
        .complete(Some(&caller), &complete(""))
        .await
        .unwrap_err();
    assert!(matches!(replay, PasskeyRegistrationError::InvalidChallenge));

    let expired = ready();
    expired.clock.advance_minutes(5);
    let late = expired
        .handler
        .complete(Some(&caller), &complete(""))
        .await
        .unwrap_err();
    assert!(matches!(late, PasskeyRegistrationError::InvalidChallenge));
}

#[tokio::test]
async fn a_challenge_of_another_purpose_is_not_usable() {
    let rig = Parts::default().rig();
    let mut other = challenge(USER_ID);
    other.purpose = PasskeyPurpose::SignUp;
    rig.challenges.rows.lock().unwrap().push(other);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(matches!(error, PasskeyRegistrationError::InvalidChallenge));
}

#[tokio::test]
async fn a_credential_that_does_not_verify_stores_nothing_and_burns_the_challenge() {
    for (failure, bad_request) in [
        (PasskeyError::Rejected, false),
        (PasskeyError::BadRequest("Malformed."), true),
    ] {
        let rig = Parts {
            verifier: FakeVerifier {
                attestation: Err(failure),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        }
        .rig()
        .with_challenge(USER_ID);
        let caller = signed_in(USER_ID);

        let error = rig
            .handler
            .complete(Some(&caller), &complete(""))
            .await
            .unwrap_err();

        assert_eq!(
            matches!(
                error,
                PasskeyRegistrationError::Passkey(PasskeyError::BadRequest(_))
            ),
            bad_request
        );
        assert_eq!(rig.credentials.all().len(), 0);
        let replay = rig
            .handler
            .complete(Some(&caller), &complete(""))
            .await
            .unwrap_err();
        assert!(matches!(replay, PasskeyRegistrationError::InvalidChallenge));
    }
}

#[tokio::test]
async fn a_password_that_changes_during_the_registration_stores_nothing() {
    let mut parts = Parts::default();
    parts.credentials.password_changed = true;
    let rig = parts.rig().with_challenge(USER_ID);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::Unauthenticated),
        "{error:?}"
    );
    assert_eq!(rig.credentials.all(), []);
}

#[tokio::test]
async fn a_credential_that_is_stored_already_is_a_conflict() {
    let parts = Parts::default();
    parts
        .credentials
        .rows
        .lock()
        .unwrap()
        .push(stored_credential(OTHER_USER, CREDENTIAL_ID));
    let rig = parts.rig().with_challenge(USER_ID);

    let error = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyRegistrationError::CredentialTaken),
        "{error:?}"
    );
    assert_eq!(rig.credentials.all().len(), 1);
}

#[tokio::test]
async fn failing_stores_fail_the_second_step() {
    let challenges = Parts {
        challenges: MemoryChallenges {
            failing: Failing::Everything,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    };
    let credentials = Parts {
        credentials: MemoryCredentials {
            failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    };
    for parts in [challenges, credentials] {
        let rig = parts.rig().with_challenge(USER_ID);
        let error = rig
            .handler
            .complete(Some(&signed_in(USER_ID)), &complete(""))
            .await
            .unwrap_err();
        assert!(
            matches!(error, PasskeyRegistrationError::Failed(_)),
            "{error:?}"
        );
    }
}

#[tokio::test]
async fn a_challenge_that_cannot_be_removed_does_not_undo_the_registration() {
    let rig = Parts {
        challenges: MemoryChallenges {
            failing: Failing::Delete,
            ..MemoryChallenges::default()
        },
        ..Parts::default()
    }
    .rig()
    .with_challenge(USER_ID);
    let (recorder, _guard) = test_support::log::LogRecorder::install();

    let id = rig
        .handler
        .complete(Some(&signed_in(USER_ID)), &complete(""))
        .await
        .unwrap();

    assert_eq!(id, CREDENTIAL_ID);
    assert_eq!(rig.credentials.all().len(), 1);
    assert_eq!(CHALLENGE_ID, rig.challenges.only().id);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the passkey registration challenge could not be removed"
    );
    assert_eq!(lines[0].field("challenge_id"), Some(CHALLENGE_ID));
}

#[tokio::test]
async fn the_doubles_answer_the_operations_that_the_registration_never_uses() {
    use super::doubles::{MemoryChallenges, MemoryCredentials};

    test_support::exercise::passkey_challenges(&MemoryChallenges::default()).await;
    test_support::exercise::passkey_credentials(&MemoryCredentials::default()).await;
}

#[test]
fn the_debug_form_of_a_registration_request_names_the_challenge_only() {
    let request = super::CompletePasskeyRegistration {
        challenge_id: "c1".to_owned(),
        credential: serde_json::json!({}),
        label: "secret label".to_owned(),
        client_address: String::new(),
    };

    let text = format!("{request:?}");

    assert!(text.contains("c1"));
    assert!(!text.contains("secret label"));
}

#[tokio::test]
async fn a_completion_by_an_anonymous_caller_is_audited() {
    let rig = ready();

    let refused = rig.handler.complete(None, &complete("Laptop")).await;

    assert!(refused.is_err());
    let lines = rig.audit.events();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].kind, AuditKind::AccountChangeRefused);
    assert_eq!(lines[0].subject, AuditSubject::Anonymous);
    assert_eq!(lines[0].client_ip, Some(CLIENT.parse().unwrap()));
}
