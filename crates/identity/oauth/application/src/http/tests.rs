use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::*;
use crate::fakes::{Fault, Fixture, SETTINGS, confidential, fixture, working};
use crate::grant::client_credentials::ClientCredentialsGrant;

const BASIC_OK: &str = "Basic Q2xpZW50Q3JlZElkOnNlY3JldA==";
const BASIC_WRONG: &str = "Basic Q2xpZW50Q3JlZElkOndyb25n";

fn endpoint(fixture: &Fixture) -> Arc<TokenEndpoint> {
    Arc::new(TokenEndpoint::new(vec![Arc::new(
        ClientCredentialsGrant::new(
            Arc::clone(&fixture.authenticator),
            Arc::clone(&fixture.issuance),
        ),
    )]))
}

fn app(state: OAuthState) -> Router {
    router::<OAuthState>().split_for_parts().0.with_state(state)
}

fn working_app() -> Router {
    app(OAuthState {
        token_endpoint: Some(endpoint(&working(vec![confidential()]))),
        ..OAuthState::default()
    })
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

async fn post(app: Router, content_type: &str, authorization: Option<&str>, body: &str) -> Answer {
    let mut request = Request::post("/oauth/token").header(CONTENT_TYPE, content_type);
    if let Some(authorization) = authorization {
        request = request.header(AUTHORIZATION, authorization);
    }
    let response = app
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap(),
    }
}

#[tokio::test]
async fn a_json_request_gets_a_bearer_token() {
    let answer = post(
        working_app(),
        "application/json",
        Some(BASIC_OK),
        r#"{"grant_type":"client_credentials"}"#,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK);
    let json = answer.json();
    assert_eq!(json["token_type"], "Bearer");
    assert_eq!(json["expires_in"], 3600);
    assert!(
        json["access_token"]
            .as_str()
            .unwrap()
            .starts_with("signed:ClientCredId:")
    );
    assert!(json.get("refresh_token").is_none());
    assert_eq!(
        answer.headers[CONTENT_TYPE],
        "application/json; charset=UTF-8"
    );
    assert_eq!(answer.headers[PRAGMA], "no-cache");
}

#[tokio::test]
async fn an_error_answer_is_never_cached() {
    let body = r#"{"grant_type":"client_credentials"}"#;

    let refused = post(working_app(), "application/json", Some(BASIC_WRONG), body).await;
    let unsupported = post(
        working_app(),
        "application/json",
        Some(BASIC_OK),
        r#"{"grant_type":"nope"}"#,
    )
    .await;

    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unsupported.status, StatusCode::BAD_REQUEST);
    for answer in [refused, unsupported] {
        assert_eq!(answer.headers[CACHE_CONTROL], "no-store, private");
        assert_eq!(answer.headers[PRAGMA], "no-cache");
    }
}

#[tokio::test]
async fn the_members_of_a_token_answer_come_in_the_order_of_league() {
    let answer = post(
        working_app(),
        "application/json",
        Some(BASIC_OK),
        r#"{"grant_type":"client_credentials"}"#,
    )
    .await;

    let token = answer.body.find("token_type").unwrap();
    let expires = answer.body.find("expires_in").unwrap();
    let access = answer.body.find("access_token").unwrap();
    assert!(token < expires && expires < access);
}

#[tokio::test]
async fn a_form_request_with_body_credentials_gets_a_token() {
    let answer = post(
        working_app(),
        "application/x-www-form-urlencoded",
        None,
        "grant_type=client_credentials&client_id=ClientCredId&client_secret=secret&scope=email",
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK);
}

#[tokio::test]
async fn bad_credentials_are_a_401_with_the_challenge_of_the_scheme() {
    let body = r#"{"grant_type":"client_credentials"}"#;

    let basic = post(working_app(), "application/json", Some(BASIC_WRONG), body).await;
    let bearer = post(working_app(), "application/json", Some("Bearer abc"), body).await;
    let none = post(
        working_app(),
        "application/json",
        None,
        r#"{"grant_type":"client_credentials","client_id":"x","client_secret":"y"}"#,
    )
    .await;

    assert_eq!(basic.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        basic.json(),
        json!({
            "error": "invalid_client",
            "error_description": "Client authentication failed",
        })
    );
    assert_eq!(basic.headers[WWW_AUTHENTICATE], "Basic realm=\"OAuth\"");
    assert_eq!(bearer.status, StatusCode::BAD_REQUEST);
    assert_eq!(none.status, StatusCode::UNAUTHORIZED);
    assert!(none.headers.get(WWW_AUTHENTICATE).is_none());
}

#[tokio::test]
async fn a_bearer_header_on_a_401_is_challenged_as_bearer() {
    let body = r#"{"grant_type":"client_credentials","client_id":"x","client_secret":"y"}"#;

    let answer = post(working_app(), "application/json", Some("Bearer abc"), body).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers[WWW_AUTHENTICATE], "Bearer realm=\"OAuth\"");
}

#[tokio::test]
async fn the_password_grant_is_an_unsupported_grant_type_with_a_hint() {
    let answer = post(
        working_app(),
        "application/json",
        Some(BASIC_OK),
        r#"{"grant_type":"password","username":"a@b.c","password":"pass"}"#,
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer.json(),
        json!({
            "error": "unsupported_grant_type",
            "error_description": "The authorization grant type is not supported by the authorization server.",
            "hint": "Check that all required parameters have been provided",
        })
    );
    let hint = answer.body.find("hint").unwrap();
    assert!(answer.body.find("error_description").unwrap() < hint);
}

#[tokio::test]
async fn a_server_failure_is_the_generic_problem() {
    let broken = fixture(vec![confidential()], Fault::Signer, SETTINGS);
    let app = app(OAuthState {
        token_endpoint: Some(endpoint(&broken)),
        ..OAuthState::default()
    });

    let answer = post(
        app,
        "application/json",
        Some(BASIC_OK),
        r#"{"grant_type":"client_credentials"}"#,
    )
    .await;

    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(answer.headers[CONTENT_TYPE], "application/problem+json");
}

#[tokio::test]
async fn without_an_endpoint_the_service_is_unavailable() {
    let answer = post(app(OAuthState::default()), "application/json", None, "{}").await;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn a_refresh_token_is_part_of_the_answer_when_a_grant_issues_one() {
    let body = TokenBody::from(TokenResponse {
        access_token: "a".to_owned(),
        expires_in: 5,
        refresh_token: Some("r".to_owned()),
    });

    assert_eq!(
        serde_json::to_value(body).unwrap(),
        json!({"token_type": "Bearer", "expires_in": 5, "access_token": "a", "refresh_token": "r"})
    );
}

#[test]
fn the_document_names_the_operation_of_the_contract() {
    let (_router, document) = router::<OAuthState>().split_for_parts();

    let operation = document
        .paths
        .paths
        .get("/oauth/token")
        .and_then(|item| item.post.as_ref())
        .unwrap();

    assert_eq!(operation.operation_id.as_deref(), Some("oauth_token_post"));
    assert_eq!(operation.tags.as_deref(), Some(&["OAuth".to_owned()][..]));
    for status in ["200", "400", "401", "500"] {
        assert!(
            operation.responses.responses.contains_key(status),
            "{status}"
        );
    }
}

#[tokio::test]
async fn an_error_body_is_escaped_as_phps_json_encode_does() {
    let answer = post(
        working_app(),
        "application/json",
        Some(BASIC_OK),
        r#"{"grant_type":"client_credentials","scope":"é/𝄞"}"#,
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert!(
        answer
            .body
            .contains(r"Check the `\u00e9\/\ud834\udd1e` scope"),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn the_bearer_challenge_needs_no_space_and_an_empty_header_has_none() {
    let body = r#"{"grant_type":"client_credentials","client_id":"x","client_secret":"y"}"#;

    let bare = post(working_app(), "application/json", Some("Bearer"), body).await;
    let empty = post(working_app(), "application/json", Some(""), body).await;

    assert_eq!(bare.headers[WWW_AUTHENTICATE], "Bearer realm=\"OAuth\"");
    assert_eq!(empty.status, StatusCode::UNAUTHORIZED);
    assert!(empty.headers.get(WWW_AUTHENTICATE).is_none());
}
