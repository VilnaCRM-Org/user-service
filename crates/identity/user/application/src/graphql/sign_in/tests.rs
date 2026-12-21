use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value, json};
use shared_application::http::ClientDetails;
use test_support::users::InMemoryUsers;

use super::SignInMutation;
use crate::command::sign_in::doubles::{
    CountingLockout, EMAIL, PASSWORD, Parts, Rig, USER_ID, user,
};
use crate::graphql::UsersQuery;

const MUTATION: &str = "mutation($input: signInUserInput!) {
    signInUser(input: $input) {
        clientMutationId
        user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }
    }
}";

fn schema(rig: &Rig) -> Schema<UsersQuery, SignInMutation, EmptySubscription> {
    Schema::build(UsersQuery::default(), SignInMutation, EmptySubscription)
        .data(Arc::new(rig.handler.clone()))
        .finish()
}

fn request(input: &Value) -> Request {
    Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })))
}

async fn sign_in(rig: &Rig, input: Value) -> Response {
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
async fn the_right_credentials_answer_the_tokens_in_the_payload() {
    let rig = Parts::default().rig();

    let response = sign_in(
        &rig,
        json!({"clientMutationId": "m1", "email": EMAIL, "password": PASSWORD}),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let session = rig.sessions.sessions.lock().unwrap()[0].clone();
    assert_eq!(
        data(&response),
        json!({"signInUser": {
            "clientMutationId": "m1",
            "user": {
                "id": "/api/auth_payloads/auth-sign-in",
                "_id": "auth-sign-in",
                "success": true,
                "twoFactorEnabled": false,
                "accessToken": format!("jwt:{USER_ID}:{}", session.id),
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
    assert_eq!(session.ip_address, "203.0.113.9");
    assert_eq!(session.user_agent, "graphql-tests");
}

#[tokio::test]
async fn an_account_with_two_factor_answers_the_pending_session() {
    let rig = Parts {
        users: InMemoryUsers::new().with(user(true, &format!("plain:{PASSWORD}"))),
        ..Parts::default()
    }
    .rig();

    let response = sign_in(
        &rig,
        json!({"email": EMAIL, "password": PASSWORD, "rememberMe": true}),
    )
    .await;

    let payload = &data(&response)["signInUser"]["user"];
    assert_eq!(payload["twoFactorEnabled"], true);
    assert_eq!(payload["accessToken"], Value::Null);
    assert_eq!(
        payload["pendingSessionId"],
        rig.sessions.pending.lock().unwrap()[0].id.as_str()
    );
}

#[tokio::test]
async fn wrong_credentials_are_a_401_error() {
    let rig = Parts::default().rig();

    let response = sign_in(&rig, json!({"email": EMAIL, "password": "wrong"})).await;

    let error = error(&response);
    assert_eq!(error["message"], "Invalid credentials.");
    assert_eq!(error["extensions"]["status"], 401);
}

#[tokio::test]
async fn a_locked_account_is_a_423_error() {
    let rig = Parts {
        lockout: CountingLockout::new(0),
        ..Parts::default()
    }
    .rig();

    let response = sign_in(&rig, json!({"email": EMAIL, "password": PASSWORD})).await;

    assert_eq!(error(&response)["extensions"]["status"], 423);
}

#[tokio::test]
async fn a_body_that_breaks_the_rules_is_a_validation_error() {
    let rig = Parts::default().rig();

    let response = sign_in(&rig, json!({"email": "", "password": ""})).await;

    let error = error(&response);
    assert_eq!(error["extensions"]["code"], "VALIDATION_FAILED");
    assert_eq!(
        error["extensions"]["violations"].as_array().unwrap().len(),
        2
    );
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_request_without_client_details_still_signs_in() {
    let rig = Parts::default().rig();

    let response = schema(&rig)
        .execute(request(&json!({"email": EMAIL, "password": PASSWORD})))
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(rig.sessions.sessions.lock().unwrap()[0].ip_address, "");
}

#[tokio::test]
async fn a_schema_without_the_handler_answers_an_error() {
    let schema = Schema::build(UsersQuery::default(), SignInMutation, EmptySubscription).finish();

    let response = schema
        .execute(request(&json!({"email": "a@b.co", "password": "x"})))
        .await;

    assert_eq!(response.errors.len(), 1);
}

#[test]
fn the_mutation_has_a_debug_form() {
    assert_eq!(format!("{SignInMutation:?}"), "SignInMutation");
}
