use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{ALLOW, CONTENT_TYPE};
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::response::IntoResponse as _;
use axum::routing::get;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_domain::{Arg, Domain, Locale, Translator};
use tower::ServiceExt as _;

use super::{localize, render_problems};
use crate::http::problem::{Problem, Violation};

#[derive(Debug)]
struct Echo;

impl Translator for Echo {
    fn translate(&self, locale: Locale, domain: Domain, key: &str, args: &[(&str, Arg)]) -> String {
        format!("{}/{domain:?}/{key}/{}", locale.code(), args.len())
    }
}

fn violation(message: &str) -> Violation {
    Violation {
        property_path: "email".to_owned(),
        message: message.to_owned(),
        code: Some("c".to_owned()),
    }
}

#[test]
fn localize_translates_title_and_detail_of_a_translated_problem() {
    let problem = localize(Problem::not_found(), Locale::Uk, &Echo);

    assert_eq!(
        problem.displayed_title(),
        "uk/Messages/error.not.found.http/0"
    );
    assert_eq!(
        problem.detail.as_deref(),
        Some("uk/Messages/error.not.found.http/0")
    );
    assert!(problem.translation().is_none());
}

#[test]
fn localize_translates_only_the_detail_unless_the_title_is_translated_too() {
    let problem = Problem::translated(StatusCode::CONFLICT, "error.x", vec![("a", Arg::from("1"))]);

    let problem = localize(problem, Locale::En, &Echo);

    assert_eq!(problem.displayed_title(), "An error occurred");
    assert_eq!(problem.detail.as_deref(), Some("en/Messages/error.x/1"));
}

#[test]
fn localize_translates_the_violation_messages_and_rebuilds_the_detail() {
    let problem = Problem::validation_failed(vec![violation("not.blank")]);

    let problem = localize(problem, Locale::Uk, &Echo);

    let message = "uk/Validators/not.blank/0";
    assert_eq!(problem.violations.first().unwrap().message, message);
    assert_eq!(problem.detail, Some(format!("email: {message}")));
}

#[test]
fn the_length_messages_are_given_their_limit() {
    let problem = Problem::validation_failed(vec![
        violation("length.max"),
        violation("initials.invalid.length"),
    ]);

    let problem = localize(problem, Locale::En, &Echo);

    let messages: Vec<&str> = problem
        .violations
        .iter()
        .map(|violation| violation.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "en/Validators/length.max/1",
            "en/Validators/initials.invalid.length/1"
        ]
    );
}

#[test]
fn localize_keeps_a_plain_problem() {
    let plain = Problem::new(StatusCode::CONFLICT).with_detail("kept");

    assert_eq!(localize(plain.clone(), Locale::Uk, &Echo), plain);
}

async fn translated() -> Problem {
    Problem::not_found()
}

async fn plain() -> Problem {
    Problem::new(StatusCode::CONFLICT).with_detail("plain")
}

async fn with_header() -> impl axum::response::IntoResponse {
    ([(ALLOW, "GET")], Problem::not_found())
}

async fn fine() -> &'static str {
    "fine"
}

fn router() -> Router {
    let translator: Arc<dyn Translator> = Arc::new(Echo);
    Router::new()
        .route("/translated", get(translated))
        .route("/plain", get(plain))
        .route("/header", get(with_header))
        .route("/fine", get(fine))
        .layer(from_fn_with_state(translator, render_problems))
}

async fn get_json(uri: &str) -> (StatusCode, Option<String>, Value, String) {
    let response = router()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let allow = response
        .headers()
        .get(ALLOW)
        .map(|value| value.to_str().unwrap().to_owned());
    let content_type = response.headers()[CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, allow, body, content_type)
}

#[tokio::test]
async fn a_translated_problem_is_rendered_in_english_without_a_negotiated_locale() {
    let (status, _allow, body, content_type) = get_json("/translated").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(content_type, "application/problem+json");
    assert_eq!(body["detail"], "en/Messages/error.not.found.http/0");
    assert_eq!(body["title"], "en/Messages/error.not.found.http/0");
}

#[tokio::test]
async fn the_headers_of_the_original_response_survive() {
    let (_status, allow, _body, _type) = get_json("/header").await;

    assert_eq!(allow.as_deref(), Some("GET"));
}

#[tokio::test]
async fn the_locale_of_the_request_selects_the_language() {
    let response = router()
        .layer(axum::middleware::from_fn(crate::i18n::negotiate_locale))
        .oneshot(
            Request::get("/translated")
                .header("accept-language", "uk")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["detail"], "uk/Messages/error.not.found.http/0");
}

#[tokio::test]
async fn a_plain_problem_and_a_normal_response_pass_through() {
    let (_status, _allow, body, _type) = get_json("/plain").await;
    assert_eq!(body["detail"], "plain");

    let response = router()
        .oneshot(Request::get("/fine").body(Body::empty()).unwrap())
        .await
        .unwrap()
        .into_response();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json!(response.headers().contains_key(ALLOW)), json!(false));
}

#[test]
fn a_violation_key_carries_its_numeric_arguments() {
    let problem = Problem::validation_failed(vec![
        violation("batch.too_large?max=100"),
        violation("what?is=this"),
        violation("what?is"),
        violation("length.max"),
        violation("length.max?limit=254"),
    ]);

    let problem = localize(problem, Locale::En, &Echo);

    let messages: Vec<&str> = problem
        .violations
        .iter()
        .map(|violation| violation.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "en/Validators/batch.too_large/1",
            "en/Validators/what?is=this/0",
            "en/Validators/what?is/0",
            "en/Validators/length.max/1",
            "en/Validators/length.max/1",
        ]
    );
}

#[tokio::test]
async fn the_rendered_problem_keeps_exactly_one_content_type_and_the_other_headers() {
    let response = router()
        .oneshot(Request::get("/header").body(Body::empty()).unwrap())
        .await
        .unwrap();

    let types: Vec<_> = response.headers().get_all(CONTENT_TYPE).iter().collect();
    assert_eq!(types, ["application/problem+json"]);
    assert_eq!(response.headers().get_all(ALLOW).iter().count(), 1);
}
