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

/// A payload with a value in every field, served by a root object, so that each resolver can be
/// read back from a query.
struct Root(SignInUserPayloadData);

#[async_graphql::Object]
impl Root {
    async fn payload(&self) -> SignInUserPayloadData {
        self.0.clone()
    }
}

#[tokio::test]
async fn every_field_resolves_to_the_value_it_holds() {
    let data = SignInUserPayloadData {
        id: async_graphql::ID::from("/iri"),
        raw_id: "raw".to_owned(),
        success: false,
        two_factor_enabled: Some(false),
        access_token: Some("access".to_owned()),
        refresh_token: Some("refresh".to_owned()),
        pending_session_id: Some("pending".to_owned()),
        challenge_id: Some("challenge".to_owned()),
        public_key: Some(Iterable(
            Value::from_json(serde_json::json!({"k": 1})).unwrap(),
        )),
        credential_id: Some("credential".to_owned()),
        otpauth_uri: Some("otpauth".to_owned()),
        secret: Some("secret".to_owned()),
        recovery_codes: Iterable(Value::from_json(serde_json::json!(["AAAA-BBBB"])).unwrap()),
        recovery_codes_remaining: Some(3),
        warning: Some("warning".to_owned()),
    };
    let schema = async_graphql::Schema::build(
        Root(data),
        async_graphql::EmptyMutation,
        async_graphql::EmptySubscription,
    )
    .finish();

    let response = schema
        .execute(
            "{ payload { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId \
             challengeId publicKey credentialId otpauthUri secret recoveryCodes \
             recoveryCodesRemaining warning } }",
        )
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        response.data.into_json().unwrap(),
        serde_json::json!({"payload": {
            "id": "/iri",
            "_id": "raw",
            "success": false,
            "twoFactorEnabled": false,
            "accessToken": "access",
            "refreshToken": "refresh",
            "pendingSessionId": "pending",
            "challengeId": "challenge",
            "publicKey": {"k": 1},
            "credentialId": "credential",
            "otpauthUri": "otpauth",
            "secret": "secret",
            "recoveryCodes": ["AAAA-BBBB"],
            "recoveryCodesRemaining": 3,
            "warning": "warning"
        }})
    );
}

#[test]
fn the_debug_output_shows_the_id_and_hides_the_tokens() {
    let mut data = SignInUserPayloadData::of(&tokens());
    data.id = async_graphql::ID::from("/iri");

    let text = format!("{data:?}");

    assert!(
        text.starts_with("SignInUserPayloadData { id: ID(\"/iri\"),"),
        "{text}"
    );
    assert!(text.ends_with('}'), "{text}");
    assert!(!text.contains("access"), "{text}");
}
