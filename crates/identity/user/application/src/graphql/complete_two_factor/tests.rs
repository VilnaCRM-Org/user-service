use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value, json};

use super::CompleteTwoFactorMutation;
use crate::command::complete_two_factor::doubles::{PENDING_ID, Parts, Rig};
use crate::command::two_factor::doubles::{CODE, USER_ID};
use crate::graphql::UsersQuery;

const MUTATION: &str = "mutation($input: completeTwoFactorUserInput!) {
    completeTwoFactorUser(input: $input) {
        clientMutationId
        user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }
    }
}";

fn schema(rig: &Rig) -> Schema<UsersQuery, CompleteTwoFactorMutation, EmptySubscription> {
    Schema::build(
        UsersQuery::default(),
        CompleteTwoFactorMutation,
        EmptySubscription,
    )
    .data(Arc::new(rig.handler.clone()))
    .finish()
}

fn request(input: &Value) -> Request {
    Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })))
}

async fn complete(rig: &Rig, input: Value) -> Response {
    schema(rig).execute(request(&input)).await
}

fn data(response: &Response) -> Value {
    serde_json::to_value(&response.data).unwrap()
}

fn error(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn a_valid_code_answers_the_tokens_in_the_payload() {
    let rig = Parts::pending(false).rig();

    let response = complete(
        &rig,
        json!({"clientMutationId": "m1", "pendingSessionId": PENDING_ID, "twoFactorCode": CODE}),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let session_id = rig.sessions.sessions.lock().unwrap()[0].id.clone();
    assert_eq!(
        data(&response),
        json!({"completeTwoFactorUser": {
            "clientMutationId": "m1",
            "user": {
                "id": "/api/auth_payloads/auth-complete-two-factor",
                "_id": "auth-complete-two-factor",
                "success": true,
                "twoFactorEnabled": true,
                "accessToken": format!("jwt:{USER_ID}:{session_id}"),
                "refreshToken": "token-32",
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
    assert!(rig.sessions.step(PENDING_ID).is_none());
}

#[tokio::test]
async fn a_wrong_code_is_a_401_error_and_the_step_stays() {
    let rig = Parts::pending(false).rig();

    let response = complete(
        &rig,
        json!({"pendingSessionId": PENDING_ID, "twoFactorCode": "000000"}),
    )
    .await;

    let error = error(&response);
    assert_eq!(error["message"], "Invalid two-factor code.");
    assert_eq!(error["extensions"]["status"], 401);
    assert_eq!(error["extensions"]["code"], "TWO_FACTOR_CODE_INVALID");
    assert!(rig.sessions.step(PENDING_ID).is_some());
}

#[tokio::test]
async fn an_unknown_step_is_a_401_error() {
    let rig = Parts::pending(false).rig();

    let response = complete(
        &rig,
        json!({"pendingSessionId": "unknown", "twoFactorCode": CODE}),
    )
    .await;

    let error = error(&response);
    assert_eq!(error["message"], "Invalid or expired two-factor session.");
    assert_eq!(error["extensions"]["status"], 401);
}

#[tokio::test]
async fn a_blank_field_is_a_validation_error() {
    let rig = Parts::pending(false).rig();

    let response = complete(
        &rig,
        json!({"pendingSessionId": "", "twoFactorCode": "not-valid"}),
    )
    .await;

    let error = error(&response);
    assert_eq!(error["extensions"]["code"], "VALIDATION_FAILED");
    assert_eq!(
        error["extensions"]["violations"].as_array().unwrap().len(),
        2
    );
    assert!(rig.sessions.step(PENDING_ID).is_some());
}

#[tokio::test]
async fn a_schema_without_the_handler_answers_an_error() {
    let schema = Schema::build(
        UsersQuery::default(),
        CompleteTwoFactorMutation,
        EmptySubscription,
    )
    .finish();

    let response = schema
        .execute(request(
            &json!({"pendingSessionId": "p", "twoFactorCode": CODE}),
        ))
        .await;

    assert_eq!(response.errors.len(), 1);
}

#[test]
fn the_mutation_has_a_debug_form() {
    assert_eq!(
        format!("{CompleteTwoFactorMutation:?}"),
        "CompleteTwoFactorMutation"
    );
}
