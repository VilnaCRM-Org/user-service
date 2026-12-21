use std::time::{Duration, SystemTime};

use shared_domain::{Classified as _, ErrorClass};
use uuid::Uuid;

use super::{
    Backup, ChallengeContext, DEFAULT_LABEL, PasskeyChallenge, PasskeyCredential, PasskeyError,
    PasskeyPurpose, PasskeyRecord, PasskeyStoreError, StartedCeremony,
};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn ceremony() -> StartedCeremony {
    StartedCeremony {
        challenge: "Y2hhbGxlbmdl".to_owned(),
        options: "{}".to_owned(),
        state: "{\"state\":1}".to_owned(),
    }
}

fn challenge() -> PasskeyChallenge {
    PasskeyChallenge::issue(
        "01CHALLENGE".to_owned(),
        PasskeyPurpose::SignUp,
        ceremony(),
        at(1_000),
        Duration::from_secs(300),
    )
}

fn record(sign_count: u32) -> PasskeyRecord {
    PasskeyRecord {
        credential_id: "Y3JlZA".to_owned(),
        public_key: vec![1, 2, 3],
        sign_count,
        transports: vec!["internal".to_owned()],
        aaguid: Uuid::nil(),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: true,
            status: false,
        },
        uv_initialized: true,
        user_handle: b"user".to_vec(),
    }
}

#[test]
fn every_purpose_round_trips_through_the_text_that_is_stored() {
    for purpose in [
        PasskeyPurpose::SignUp,
        PasskeyPurpose::Registration,
        PasskeyPurpose::Authentication,
    ] {
        assert_eq!(PasskeyPurpose::parse(purpose.as_str()), Some(purpose));
    }
    assert_eq!(PasskeyPurpose::SignUp.as_str(), "signup");
    assert_eq!(PasskeyPurpose::Registration.as_str(), "registration");
    assert_eq!(PasskeyPurpose::Authentication.as_str(), "authentication");
    assert_eq!(PasskeyPurpose::parse("other"), None);
}

#[test]
fn an_issued_challenge_is_unclaimed_and_carries_the_ceremony() {
    let challenge = challenge();

    assert_eq!(challenge.challenge, "Y2hhbGxlbmdl");
    assert_eq!(challenge.options, "{}");
    assert_eq!(challenge.state, "{\"state\":1}");
    assert_eq!(challenge.created_at, at(1_000));
    assert_eq!(challenge.expires_at, at(1_300));
    assert!(!challenge.is_consumed());
}

#[test]
fn a_challenge_is_expired_at_its_expiry_and_after_it_and_not_before() {
    let challenge = challenge();

    assert!(!challenge.is_expired(at(1_000)));
    assert!(!challenge.is_expired(at(1_299)));
    assert!(challenge.is_expired(at(1_300)));
    assert!(challenge.is_expired(at(1_301)));
}

#[test]
fn a_claimed_challenge_is_consumed() {
    let mut challenge = challenge();
    challenge.consumed_at = Some(at(1_001));

    assert!(challenge.is_consumed());
}

#[test]
fn a_ttl_that_overflows_leaves_the_challenge_expiring_when_it_was_issued() {
    let challenge = PasskeyChallenge::issue(
        "id".to_owned(),
        PasskeyPurpose::Authentication,
        ceremony(),
        at(5),
        Duration::MAX,
    );

    assert!(challenge.is_expired(at(5)));
}

#[test]
fn a_credential_gets_the_label_trimmed_or_the_default_when_it_is_blank() {
    let named = PasskeyCredential::register(
        "id".to_owned(),
        "user".to_owned(),
        record(0),
        "  Work laptop ",
        at(1),
    );
    let blank =
        PasskeyCredential::register("id".to_owned(), "user".to_owned(), record(0), "  \t", at(1));

    assert_eq!(named.label, "Work laptop");
    assert_eq!(blank.label, DEFAULT_LABEL);
    assert_eq!(blank.label, "Passkey");
    assert_eq!(blank.created_at, at(1));
    assert_eq!(blank.last_used_at, None);
}

#[test]
fn a_used_credential_has_the_new_record_and_the_time_of_use() {
    let credential =
        PasskeyCredential::register("id".to_owned(), "user".to_owned(), record(1), "", at(1))
            .used(record(2), at(9));

    assert_eq!(credential.record.sign_count, 2);
    assert_eq!(credential.last_used_at, Some(at(9)));
    assert_eq!(credential.label, "Passkey");
}

#[test]
fn the_usage_of_a_record_is_what_a_sign_in_advances() {
    let usage = record(7).usage();

    assert_eq!(usage.sign_count, 7);
    assert!(usage.backup.eligible);
    assert!(!usage.backup.status);
}

#[test]
fn the_errors_carry_the_detail_php_answered_with_and_their_class() {
    assert_eq!(
        PasskeyError::BadRequest(super::INVALID_PAYLOAD).to_string(),
        "Invalid passkey credential payload."
    );
    assert_eq!(
        PasskeyError::Rejected.to_string(),
        "Invalid passkey credential."
    );
    assert_eq!(
        super::ATTESTATION_REQUIRED,
        "Passkey attestation response is required."
    );
    assert_eq!(
        super::ASSERTION_REQUIRED,
        "Passkey assertion response is required."
    );
    assert_eq!(
        PasskeyError::BadRequest("x").class(),
        ErrorClass::Validation
    );
    assert_eq!(PasskeyError::Rejected.class(), ErrorClass::Unauthenticated);
    assert_eq!(PasskeyError::Internal.class(), ErrorClass::Internal);
    assert_eq!(PasskeyStoreError.class(), ErrorClass::Transient);
    assert_ne!(PasskeyError::Internal.to_string(), "");
    assert_ne!(PasskeyStoreError.to_string(), "");
}

#[test]
fn a_challenge_keeps_the_context_of_its_ceremony() {
    let context = ChallengeContext {
        email: Some("a@example.com".to_owned()),
        remember_me: true,
        ..ChallengeContext::default()
    };

    let challenge = challenge().with_context(context.clone());

    assert_eq!(challenge.context, context);
}
