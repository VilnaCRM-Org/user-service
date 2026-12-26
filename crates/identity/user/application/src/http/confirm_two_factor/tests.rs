use axum::http::StatusCode;
use serde_json::json;

use super::RecoveryCodesOutput;
use crate::command::two_factor::doubles::{CODE, Parts, user_record};
use crate::http::two_factor::TwoFactorState;
use crate::http::two_factor::harness::{app, post_as_user};
use crate::http::two_factor_router;

const URI: &str = "/2fa/confirm";

fn body(code: &str) -> String {
    json!({ "twoFactorCode": code }).to_string()
}

#[tokio::test]
async fn the_first_code_answers_200_with_eight_recovery_codes() {
    let app = app(Parts::started());

    let answer = post_as_user(&app, URI, &body(CODE)).await;

    assert_eq!(answer.status, StatusCode::OK);
    let codes = answer.body["recovery_codes"].as_array().unwrap();
    assert_eq!(codes.len(), 8);
    assert!(codes.iter().all(|code| code.as_str().unwrap().len() == 9));
}

#[tokio::test]
async fn a_wrong_code_is_a_401() {
    let app = app(Parts::started());

    let answer = post_as_user(&app, URI, &body("000000")).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.body["detail"], "Invalid two-factor code.");
}

#[tokio::test]
async fn every_audit_line_names_the_address_of_the_request() {
    let app = app(Parts::started());

    post_as_user(&app, URI, &body("000000")).await;
    post_as_user(&app, URI, &body(CODE)).await;

    let addresses: Vec<_> = app.rig.audit.events().iter().map(|e| e.client_ip).collect();
    assert_eq!(addresses, [Some("198.51.100.4".parse().unwrap()); 3]);
}

#[tokio::test]
async fn a_setup_that_was_never_started_is_a_401() {
    let app = app(Parts::of(user_record(false, None)));

    let answer = post_as_user(&app, URI, &body(CODE)).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.body["detail"], "Two-factor setup not initiated.");
}

#[tokio::test]
async fn an_account_with_two_factor_authentication_is_a_409() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, &body(CODE)).await;

    assert_eq!(answer.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_code_of_the_wrong_shape_or_none_is_a_422() {
    let app = app(Parts::started());

    for payload in [body("12345"), body(""), "{}".to_owned()] {
        let answer = post_as_user(&app, URI, &payload).await;

        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
    }
}

#[test]
fn the_debug_form_hides_the_codes() {
    let output = RecoveryCodesOutput {
        recovery_codes: vec!["AAAA-0000".to_owned()],
    };

    assert!(!format!("{output:?}").contains("AAAA"));
}

#[test]
fn the_service_token_answer_is_documented_as_a_403_problem() {
    let (_router, document) = two_factor_router::<TwoFactorState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let responses = &document["paths"]["/2fa/confirm"]["post"]["responses"];

    assert!(
        responses["403"]["content"]
            .as_object()
            .unwrap()
            .contains_key("application/problem+json")
    );
}
