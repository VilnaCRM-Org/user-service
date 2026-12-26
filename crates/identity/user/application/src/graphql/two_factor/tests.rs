use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value, json};
use shared_application::http::ClientDetails;
use user_domain::access_token::Principal;

use super::TwoFactorMutation;
use crate::command::two_factor::doubles::{
    CODE, EMAIL, Parts, Rig, SECRET, USER_ID, caller, user_record,
};
use crate::graphql::UsersQuery;
use crate::http::two_factor::TwoFactorState;
use std::sync::Arc;

const FIELDS: &str = "id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning";

fn schema(
    parts: Parts,
) -> (
    Schema<UsersQuery, TwoFactorMutation, EmptySubscription>,
    Rig,
) {
    let rig = parts.rig();
    let state = TwoFactorState {
        setup: Arc::new(rig.setup.clone()),
        confirm: Arc::new(rig.confirm.clone()),
        disable: Arc::new(rig.disable.clone()),
        regenerate: Arc::new(rig.regenerate.clone()),
    };
    let schema = Schema::build(UsersQuery::default(), TwoFactorMutation, EmptySubscription)
        .data(state)
        .finish();
    (schema, rig)
}

async fn run(
    schema: &Schema<UsersQuery, TwoFactorMutation, EmptySubscription>,
    field: &str,
    input: &Value,
    principal: Option<Principal>,
) -> Response {
    let query = format!(
        "mutation($input: {field}Input!) {{ {field}(input: $input) {{ clientMutationId user {{ {FIELDS} }} }} }}"
    );
    let mut request =
        Request::new(query).variables(Variables::from_json(json!({ "input": input })));
    if let Some(principal) = principal {
        request = request.data(principal);
    }
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema.execute(request.data(client)).await
}

fn data(response: &Response) -> Value {
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    serde_json::to_value(&response.data).unwrap()
}

fn error(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn the_setup_answers_the_secret_and_the_uri() {
    let (schema, _rig) = schema(Parts::of(user_record(false, None)));

    let response = run(
        &schema,
        "setupTwoFactorUser",
        &json!({"clientMutationId": "m1"}),
        Some(caller()),
    )
    .await;

    assert_eq!(
        data(&response),
        json!({"setupTwoFactorUser": {
            "clientMutationId": "m1",
            "user": {
                "id": "/api/auth_payloads/auth-setup-two-factor",
                "_id": "auth-setup-two-factor",
                "success": true,
                "twoFactorEnabled": null,
                "accessToken": null,
                "refreshToken": null,
                "pendingSessionId": null,
                "challengeId": null,
                "publicKey": null,
                "credentialId": null,
                "otpauthUri": format!("otpauth://totp/{EMAIL}?secret={SECRET}"),
                "secret": SECRET,
                "recoveryCodes": [],
                "recoveryCodesRemaining": null,
                "warning": null,
            },
        }})
    );
}

#[tokio::test]
async fn the_confirmation_answers_the_recovery_codes() {
    let (schema, _rig) = schema(Parts::started());

    let response = run(
        &schema,
        "confirmTwoFactorUser",
        &json!({"twoFactorCode": CODE}),
        Some(caller()),
    )
    .await;

    let data = data(&response);
    let user = &data["confirmTwoFactorUser"]["user"];
    assert_eq!(user["_id"], "auth-confirm-two-factor");
    assert_eq!(user["recoveryCodes"].as_array().unwrap().len(), 8);
    assert_eq!(user["secret"], Value::Null);
    assert_eq!(
        data["confirmTwoFactorUser"]["clientMutationId"],
        Value::Null
    );
}

#[tokio::test]
async fn a_wrong_confirmation_code_is_a_401_error_with_its_code() {
    let (schema, _rig) = schema(Parts::started());

    let response = run(
        &schema,
        "confirmTwoFactorUser",
        &json!({"twoFactorCode": "000000"}),
        Some(caller()),
    )
    .await;

    let error = error(&response);
    assert_eq!(error["message"], "Invalid two-factor code.");
    assert_eq!(error["extensions"]["status"], 401);
    assert_eq!(error["extensions"]["code"], "TWO_FACTOR_CODE_INVALID");
}

#[tokio::test]
async fn a_code_of_the_wrong_shape_is_a_validation_error() {
    let (schema, rig) = schema(Parts::started());

    for field in ["confirmTwoFactorUser", "disableTwoFactorUser"] {
        let response = run(
            &schema,
            field,
            &json!({"twoFactorCode": "12345"}),
            Some(caller()),
        )
        .await;

        assert_eq!(
            error(&response)["extensions"]["code"],
            "VALIDATION_FAILED",
            "{field}"
        );
    }
    assert!(rig.enrollment.enabled.lock().unwrap().is_empty());
}

#[tokio::test]
async fn disabling_answers_the_success_payload() {
    let (schema, rig) = schema(Parts::enabled());

    let response = run(
        &schema,
        "disableTwoFactorUser",
        &json!({"clientMutationId": "d", "twoFactorCode": CODE}),
        Some(caller()),
    )
    .await;

    let data = data(&response);
    assert_eq!(data["disableTwoFactorUser"]["user"]["_id"], "auth-success");
    assert_eq!(data["disableTwoFactorUser"]["clientMutationId"], "d");
    assert_eq!(rig.enrollment.disabled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn every_audit_line_names_the_address_of_the_request() {
    for (parts, field, lines) in [
        (Parts::started(), "confirmTwoFactorUser", 2),
        (Parts::enabled(), "disableTwoFactorUser", 1),
    ] {
        let (schema, rig) = schema(parts);

        run(
            &schema,
            field,
            &json!({"twoFactorCode": CODE}),
            Some(caller()),
        )
        .await;

        let events = rig.audit.events();
        assert_eq!(events.len(), lines, "{field}");
        for event in events {
            assert_eq!(event.client_ip, Some("203.0.113.9".parse().unwrap()));
        }
    }
}

#[tokio::test]
async fn the_audit_of_a_refusal_names_the_address_of_the_request() {
    for (mut parts, field) in [
        (Parts::of(user_record(false, None)), "setupTwoFactorUser"),
        (Parts::enabled(), "regenerateRecoveryCodesUser"),
    ] {
        parts.sessions.session = None;
        let (schema, rig) = schema(parts);

        run(&schema, field, &json!({}), Some(caller())).await;

        let events = rig.audit.events();
        assert_eq!(events.len(), 1, "{field}");
        assert_eq!(events[0].client_ip, Some("203.0.113.9".parse().unwrap()));
    }
}

#[tokio::test]
async fn disabling_without_two_factor_authentication_is_a_403_error_with_its_code() {
    let (schema, _rig) = schema(Parts::started());

    let response = run(
        &schema,
        "disableTwoFactorUser",
        &json!({"twoFactorCode": CODE}),
        Some(caller()),
    )
    .await;

    let error = error(&response);
    assert_eq!(error["extensions"]["status"], 403);
    assert_eq!(error["extensions"]["code"], "TWO_FACTOR_NOT_ENABLED");
}

#[tokio::test]
async fn the_regeneration_answers_eight_new_codes() {
    let (schema, _rig) = schema(Parts::enabled());

    let response = run(
        &schema,
        "regenerateRecoveryCodesUser",
        &json!({}),
        Some(caller()),
    )
    .await;

    let data = data(&response);
    let user = &data["regenerateRecoveryCodesUser"]["user"];
    assert_eq!(user["_id"], "auth-regenerate-recovery-codes");
    assert_eq!(user["recoveryCodes"].as_array().unwrap().len(), 8);
}

#[tokio::test]
async fn an_anonymous_caller_is_denied() {
    let (schema, _rig) = schema(Parts::enabled());

    for (field, input) in [
        ("setupTwoFactorUser", json!({})),
        ("confirmTwoFactorUser", json!({"twoFactorCode": CODE})),
        ("disableTwoFactorUser", json!({"twoFactorCode": CODE})),
        ("regenerateRecoveryCodesUser", json!({})),
    ] {
        let response = run(&schema, field, &input, None).await;

        assert_eq!(response.errors[0].message, "Access Denied.", "{field}");
    }
}

#[tokio::test]
async fn a_token_without_the_user_role_is_denied() {
    let (schema, _rig) = schema(Parts::enabled());
    let service = Principal::new(USER_ID.to_owned(), None, vec!["ROLE_SERVICE".to_owned()]);

    let response = run(
        &schema,
        "regenerateRecoveryCodesUser",
        &json!({}),
        Some(service),
    )
    .await;

    assert_eq!(response.errors[0].message, "Access Denied.");
}

#[tokio::test]
async fn a_schema_without_the_state_answers_an_error() {
    let schema =
        Schema::build(UsersQuery::default(), TwoFactorMutation, EmptySubscription).finish();

    let response = run(&schema, "setupTwoFactorUser", &json!({}), Some(caller())).await;

    assert_eq!(response.errors.len(), 1);
}

#[test]
fn the_mutation_has_a_debug_form() {
    assert_eq!(format!("{TwoFactorMutation:?}"), "TwoFactorMutation");
}

#[tokio::test]
async fn setting_up_twice_is_a_409_error_with_its_code() {
    let (schema, _rig) = schema(Parts::of(user_record(true, Some(SECRET))));

    let response = run(
        &schema,
        "setupTwoFactorUser",
        &json!({"clientMutationId": "m1"}),
        Some(caller()),
    )
    .await;

    assert_eq!(
        error(&response)["extensions"]["code"],
        "TWO_FACTOR_ALREADY_ENABLED"
    );
}
