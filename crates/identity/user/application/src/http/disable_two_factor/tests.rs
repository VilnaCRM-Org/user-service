use axum::http::StatusCode;
use serde_json::json;

use crate::command::two_factor::doubles::{CODE, Parts};
use crate::http::two_factor::harness::{app, post_as_user};

const URI: &str = "/2fa/disable";

fn body(code: &str) -> String {
    json!({ "twoFactorCode": code }).to_string()
}

#[tokio::test]
async fn a_totp_code_answers_204_without_a_body() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, &body(CODE)).await;

    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(answer.body.is_null());
    assert_eq!(app.rig.enrollment.disabled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_recovery_code_does_as_well() {
    let app = app(Parts::enabled());
    app.rig.store.put("r1", "AAAA-0001", false);

    let answer = post_as_user(&app, URI, &body("AAAA-0001")).await;

    assert_eq!(answer.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_wrong_code_is_a_401() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, &body("000000")).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn every_audit_line_names_the_address_of_the_request() {
    let app = app(Parts::enabled());
    app.rig.store.put("r1", "AAAA-0001", false);

    post_as_user(&app, URI, &body("000000")).await;
    post_as_user(&app, URI, &body("AAAA-0001")).await;

    let addresses: Vec<_> = app.rig.audit.events().iter().map(|e| e.client_ip).collect();
    assert_eq!(addresses, [Some("198.51.100.4".parse().unwrap()); 3]);
}

#[tokio::test]
async fn an_account_without_two_factor_authentication_is_a_403() {
    let app = app(Parts::started());

    let answer = post_as_user(&app, URI, &body(CODE)).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(
        answer.body["detail"],
        "Two-factor authentication is not enabled."
    );
}

#[tokio::test]
async fn a_code_of_the_wrong_shape_is_a_422() {
    let app = app(Parts::enabled());

    for payload in [body("12345"), body(""), "{}".to_owned()] {
        let answer = post_as_user(&app, URI, &payload).await;

        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
    }
}
