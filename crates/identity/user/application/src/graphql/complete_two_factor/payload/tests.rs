use async_graphql::Value;
use shared_application::graphql::Iterable;

use super::{
    COMPLETE_TWO_FACTOR_ID, COMPLETE_TWO_FACTOR_IRI, CompleteTwoFactorUserPayload,
    CompleteTwoFactorUserPayloadData,
};
use crate::command::complete_two_factor::Completed;
use crate::command::sign_in::session::IssuedTokens;

fn completed(remaining: Option<u64>, warning: Option<&str>) -> Completed {
    Completed {
        tokens: IssuedTokens {
            access_token: "access".to_owned(),
            refresh_token: "refresh".to_owned(),
        },
        remember_me: false,
        recovery_codes_remaining: remaining,
        warning: warning.map(str::to_owned),
    }
}

#[test]
fn the_payload_holds_the_tokens_and_says_that_two_factor_is_on() {
    let data = CompleteTwoFactorUserPayloadData::of(&completed(None, None));

    assert_eq!(data.id.as_str(), COMPLETE_TWO_FACTOR_IRI);
    assert_eq!(data.raw_id, COMPLETE_TWO_FACTOR_ID);
    assert!(data.success);
    assert_eq!(data.two_factor_enabled, Some(true));
    assert_eq!(data.access_token.as_deref(), Some("access"));
    assert_eq!(data.refresh_token.as_deref(), Some("refresh"));
    assert_eq!(data.pending_session_id, None);
    assert_eq!(data.recovery_codes, Iterable(Value::List(Vec::new())));
}

#[test]
fn without_a_warning_there_is_no_count() {
    let data = CompleteTwoFactorUserPayloadData::of(&completed(None, None));

    assert_eq!(data.recovery_codes_remaining, None);
    assert_eq!(data.warning, None);
}

#[test]
fn the_unused_fields_are_empty() {
    let data = CompleteTwoFactorUserPayloadData::of(&completed(None, None));

    assert_eq!(data.challenge_id, None);
    assert_eq!(data.public_key, None);
    assert_eq!(data.credential_id, None);
    assert_eq!(data.otpauth_uri, None);
    assert_eq!(data.secret, None);
}

#[test]
fn the_warning_and_the_count_are_carried() {
    let data = CompleteTwoFactorUserPayloadData::of(&completed(Some(1), Some("Only 1")));

    assert_eq!(data.recovery_codes_remaining, Some(1));
    assert_eq!(data.warning.as_deref(), Some("Only 1"));
}

#[test]
fn a_count_beyond_the_range_of_an_int_is_clamped() {
    let data = CompleteTwoFactorUserPayloadData::of(&completed(Some(u64::MAX), None));

    assert_eq!(data.recovery_codes_remaining, Some(i32::MAX));
}

#[test]
fn the_payload_echoes_the_client_mutation_id() {
    let payload = CompleteTwoFactorUserPayload::of(&completed(None, None), Some("abc".to_owned()));

    assert_eq!(payload.client_mutation_id.as_deref(), Some("abc"));
    assert!(payload.user.is_some());
}

#[test]
fn the_debug_output_hides_the_tokens() {
    let shown = format!(
        "{:?}",
        CompleteTwoFactorUserPayload::of(&completed(None, None), None)
    );

    assert!(!shown.contains("access\""));
    assert!(!shown.contains("refresh\""));
}
