use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value, json};
use shared_application::http::ClientDetails;
use user_domain::access_token::Principal;

use super::SignOutAllMutation;
use crate::command::sign_in::doubles::USER_ID;
use crate::command::sign_out::doubles::{Call, FakeSignOut, Rig, SESSION_ID, caller};
use crate::graphql::UsersQuery;

const MUTATION: &str = "mutation($input: signOutAllUserInput!) {
    signOutAllUser(input: $input) {
        clientMutationId
        user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }
    }
}";

fn schema(rig: &Rig) -> Schema<UsersQuery, SignOutAllMutation, EmptySubscription> {
    Schema::build(UsersQuery::default(), SignOutAllMutation, EmptySubscription)
        .data(Arc::new(rig.sign_out_all.clone()))
        .finish()
}

fn request(input: &Value, caller: Option<Principal>) -> Request {
    let request = Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })));
    match caller {
        Some(caller) => request.data(caller),
        None => request,
    }
}

async fn sign_out(rig: &Rig, input: Value, caller: Option<Principal>) -> Response {
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema(rig)
        .execute(request(&input, caller).data(client))
        .await
}

#[tokio::test]
async fn a_signed_in_caller_gets_the_success_payload_and_its_session_is_revoked() {
    let rig = Rig::default();

    let response = sign_out(&rig, json!({"clientMutationId": "m1"}), Some(caller())).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        json!({"signOutAllUser": {
            "clientMutationId": "m1",
            "user": {
                "id": "/api/auth_payloads/auth-success",
                "_id": "auth-success",
                "success": true,
                "twoFactorEnabled": null,
                "accessToken": null,
                "refreshToken": null,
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
    assert!(matches!(
        rig.calls().as_slice(),
        [Call::All { user_id, .. }] if user_id == USER_ID
    ));
}

#[tokio::test]
async fn the_audit_names_the_address_of_the_request() {
    let rig = Rig::over(FakeSignOut {
        revoked_sessions: 1,
        ..FakeSignOut::default()
    });

    sign_out(&rig, json!({}), Some(caller())).await;

    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("203.0.113.9".parse().unwrap()));
}

#[tokio::test]
async fn a_request_without_a_principal_is_a_401_error() {
    let rig = Rig::default();

    let response = sign_out(&rig, json!({}), None).await;

    let error = serde_json::to_value(&response.errors[0]).unwrap();
    assert_eq!(error["message"], "Authentication required.");
    assert_eq!(error["extensions"]["status"], 401);
    assert_eq!(rig.calls().len(), 0);
}

#[tokio::test]
async fn a_token_that_names_no_user_is_a_401_error() {
    let rig = Rig::default();
    let other = Principal::new("someone".to_owned(), None, vec!["ROLE_USER".to_owned()]);

    let response = sign_out(&rig, json!({}), Some(other)).await;

    let error = serde_json::to_value(&response.errors[0]).unwrap();
    assert_eq!(error["extensions"]["status"], 401);
}

#[tokio::test]
async fn a_principal_without_the_user_role_is_a_403_error_and_nothing_is_revoked() {
    let rig = Rig::default();
    let service = Principal::new(
        USER_ID.to_owned(),
        Some(SESSION_ID.to_owned()),
        vec!["ROLE_SERVICE".to_owned()],
    );

    let response = sign_out(&rig, json!({}), Some(service)).await;

    let error = serde_json::to_value(&response.errors[0]).unwrap();
    assert_eq!(error["extensions"]["status"], 403);
    assert_eq!(rig.calls().len(), 0);
}

#[tokio::test]
async fn a_failing_store_is_a_500_error() {
    let rig = Rig::over(FakeSignOut {
        failing: true,
        ..FakeSignOut::default()
    });

    let response = sign_out(&rig, json!({}), Some(caller())).await;

    let error = serde_json::to_value(&response.errors[0]).unwrap();
    assert_eq!(error["extensions"]["status"], 500);
}

#[tokio::test]
async fn a_schema_without_the_handler_answers_an_error() {
    let schema =
        Schema::build(UsersQuery::default(), SignOutAllMutation, EmptySubscription).finish();

    let response = schema.execute(request(&json!({}), Some(caller()))).await;

    assert_eq!(response.errors.len(), 1);
}

#[test]
fn the_mutation_has_a_debug_form() {
    assert_eq!(format!("{SignOutAllMutation:?}"), "SignOutAllMutation");
}
