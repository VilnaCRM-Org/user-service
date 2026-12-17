use async_graphql::Value;
use shared_application::graphql::Iterable;

use super::{
    REFRESH_TOKEN_ID, REFRESH_TOKEN_IRI, RefreshTokenUserPayload, RefreshTokenUserPayloadData,
};
use crate::command::sign_in::session::IssuedTokens;

fn tokens() -> IssuedTokens {
    IssuedTokens {
        access_token: "access".to_owned(),
        refresh_token: "refresh".to_owned(),
    }
}

#[test]
fn the_payload_holds_the_tokens_and_no_second_factor_state() {
    let data = RefreshTokenUserPayloadData::of(&tokens());

    assert_eq!(data.id.as_str(), REFRESH_TOKEN_IRI);
    assert_eq!(data.raw_id, REFRESH_TOKEN_ID);
    assert!(data.success);
    assert_eq!(data.two_factor_enabled, None);
    assert_eq!(data.access_token.as_deref(), Some("access"));
    assert_eq!(data.refresh_token.as_deref(), Some("refresh"));
    assert_eq!(data.pending_session_id, None);
    assert_eq!(data.recovery_codes, Iterable(Value::List(Vec::new())));
}

#[test]
fn the_unused_fields_are_empty() {
    let data = RefreshTokenUserPayloadData::of(&tokens());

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
    let payload = RefreshTokenUserPayload::of(&tokens(), Some("abc".to_owned()));

    assert_eq!(payload.client_mutation_id.as_deref(), Some("abc"));
    assert!(payload.user.is_some());
}

#[test]
fn the_debug_output_hides_the_tokens() {
    let shown = format!("{:?}", RefreshTokenUserPayload::of(&tokens(), None));

    assert!(!shown.contains("access\""));
    assert!(!shown.contains("refresh\""));
}
