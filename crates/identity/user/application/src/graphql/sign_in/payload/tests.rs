use async_graphql::Value;
use shared_application::graphql::Iterable;

use super::{SIGN_IN_ID, SIGN_IN_IRI, SignInUserPayload, SignInUserPayloadData};
use crate::command::sign_in::SignedIn;
use crate::command::sign_in::session::IssuedTokens;

fn tokens() -> SignedIn {
    SignedIn::Tokens(IssuedTokens {
        access_token: "access".to_owned(),
        refresh_token: "refresh".to_owned(),
    })
}

fn pending() -> SignedIn {
    SignedIn::TwoFactorPending {
        pending_session_id: "pending-1".to_owned(),
    }
}

#[test]
fn the_payload_of_tokens_has_no_pending_step() {
    let data = SignInUserPayloadData::of(&tokens());

    assert_eq!(data.id.as_str(), SIGN_IN_IRI);
    assert_eq!(data.raw_id, SIGN_IN_ID);
    assert!(data.success);
    assert_eq!(data.two_factor_enabled, Some(false));
    assert_eq!(data.access_token.as_deref(), Some("access"));
    assert_eq!(data.refresh_token.as_deref(), Some("refresh"));
    assert_eq!(data.pending_session_id, None);
    assert_eq!(data.recovery_codes, Iterable(Value::List(Vec::new())));
}

#[test]
fn the_payload_of_a_pending_step_has_no_tokens() {
    let data = SignInUserPayloadData::of(&pending());

    assert_eq!(data.two_factor_enabled, Some(true));
    assert_eq!(data.access_token, None);
    assert_eq!(data.refresh_token, None);
    assert_eq!(data.pending_session_id.as_deref(), Some("pending-1"));
}

#[test]
fn the_unused_fields_are_empty() {
    let data = SignInUserPayloadData::of(&tokens());

    assert_eq!(data.challenge_id, None);
    assert_eq!(data.public_key, None);
    assert_eq!(data.credential_id, None);
    assert_eq!(data.otpauth_uri, None);
    assert_eq!(data.secret, None);
    assert_eq!(data.recovery_codes_remaining, None);
    assert_eq!(data.warning, None);
}

#[test]
fn the_payload_echoes_the_client_mutation_id() {
    let payload = SignInUserPayload::of(&tokens(), Some("abc".to_owned()));

    assert_eq!(payload.client_mutation_id.as_deref(), Some("abc"));
    assert!(payload.user.is_some());
}

#[test]
fn the_debug_output_hides_the_tokens() {
    let shown = format!("{:?}", SignInUserPayload::of(&tokens(), None));

    assert!(!shown.contains("access\""));
    assert!(!shown.contains("refresh\""));
}
