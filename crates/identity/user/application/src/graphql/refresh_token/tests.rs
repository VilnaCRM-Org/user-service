use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value, json};
use shared_application::http::ClientDetails;

use super::RefreshTokenMutation;
use crate::command::refresh_token::doubles::{Parts, Rig, SESSION_ID};
use crate::command::sign_in::doubles::USER_ID;
use crate::graphql::UsersQuery;

const MUTATION: &str = "mutation($input: refreshTokenUserInput!) {
    refreshTokenUser(input: $input) {
        clientMutationId
        user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }
    }
}";

fn schema(rig: &Rig) -> Schema<UsersQuery, RefreshTokenMutation, EmptySubscription> {
    Schema::build(
        UsersQuery::default(),
        RefreshTokenMutation,
        EmptySubscription,
    )
    .data(Arc::new(rig.handler.clone()))
    .finish()
}

fn request(input: &Value) -> Request {
    Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })))
}

async fn refresh(rig: &Rig, input: Value) -> Response {
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema(rig).execute(request(&input).data(client)).await
}

fn data(response: &Response) -> Value {
    serde_json::to_value(&response.data).unwrap()
}

fn error(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn a_valid_token_answers_the_new_pair_in_the_payload() {
    let rig = Parts::default().rig();

    let response = refresh(
        &rig,
        json!({"clientMutationId": "m1", "refreshToken": "secret-0"}),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        data(&response),
        json!({"refreshTokenUser": {
            "clientMutationId": "m1",
            "user": {
                "id": "/api/auth_payloads/auth-refresh-token",
                "_id": "auth-refresh-token",
                "success": true,
                "twoFactorEnabled": null,
                "accessToken": format!("jwt:{USER_ID}:{SESSION_ID}"),
                "refreshToken": "secret-1",
                "pendingSessionId": null,
                "challengeId": null,
                "publicKey": null,
                "credentialId": null,
                "otpauthUri": null,
                "secret": null,
                "recoveryCodes": [],
                "recoveryCodesRemaining": null,
                "warning": null,
            },
        }})
    );
    assert!(rig.store.token("digest:secret-0").is_rotated());
}

#[tokio::test]
async fn an_invalid_token_is_a_401_error() {
    let rig = Parts::default().rig();

    let response = refresh(&rig, json!({"refreshToken": "invalid-token-string"})).await;

    let error = error(&response);
    assert_eq!(error["message"], "Invalid refresh token.");
    assert_eq!(error["extensions"]["status"], 401);
}

#[tokio::test]
async fn a_replayed_token_is_a_401_error_and_revokes_the_session() {
    let rig = Parts::default().rig();
    refresh(&rig, json!({"refreshToken": "secret-0"})).await;
    rig.clock.advance(std::time::Duration::from_secs(61));

    let response = refresh(&rig, json!({"refreshToken": "secret-0"})).await;

    assert_eq!(error(&response)["extensions"]["status"], 401);
    assert!(rig.store.session(SESSION_ID).is_revoked());
}

#[tokio::test]
async fn the_audit_names_the_address_of_the_request_and_not_the_one_of_the_session() {
    let rig = Parts::default().rig();

    refresh(&rig, json!({"refreshToken": "secret-0"})).await;

    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("203.0.113.9".parse().unwrap()));
}

#[tokio::test]
async fn a_blank_token_is_a_validation_error() {
    let rig = Parts::default().rig();

    let response = refresh(&rig, json!({"refreshToken": ""})).await;

    let error = error(&response);
    assert_eq!(error["extensions"]["code"], "VALIDATION_FAILED");
    assert_eq!(
        error["extensions"]["violations"].as_array().unwrap().len(),
        1
    );
    assert!(!rig.store.token("digest:secret-0").is_rotated());
}

#[tokio::test]
async fn a_schema_without_the_handler_answers_an_error() {
    let schema = Schema::build(
        UsersQuery::default(),
        RefreshTokenMutation,
        EmptySubscription,
    )
    .finish();

    let response = schema.execute(request(&json!({"refreshToken": "x"}))).await;

    assert_eq!(response.errors.len(), 1);
}

#[test]
fn the_mutation_has_a_debug_form() {
    assert_eq!(format!("{RefreshTokenMutation:?}"), "RefreshTokenMutation");
}
