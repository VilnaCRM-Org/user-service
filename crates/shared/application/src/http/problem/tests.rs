use http_body_util::BodyExt as _;
use std::fmt;

use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use axum::response::IntoResponse as _;
use rstest::rstest;
use serde_json::{Value, json};
use shared_domain::{Arg, BusError};
use test_support::log::LogRecorder;
use tracing::Level;
use validator::Validate;

use super::{
    DependencyFailure, PROBLEM_CONTENT_TYPE, Problem, TITLE_ERROR, TYPE_BLANK,
    TYPE_DEPENDENCY_UNAVAILABLE, Violation, camel_case, error_type, violation_lines,
};

async fn body_of(problem: Problem) -> (StatusCode, String, Value) {
    let response = problem.into_response();
    let status = response.status();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        serde_json::from_slice(&bytes).unwrap(),
    )
}

fn violation(path: &str, code: &str) -> Violation {
    Violation {
        property_path: path.to_owned(),
        message: format!("{path} is invalid"),
        code: Some(code.to_owned()),
    }
}

#[rstest]
#[case(StatusCode::BAD_REQUEST)]
#[case(StatusCode::NOT_FOUND)]
#[case(StatusCode::PAYLOAD_TOO_LARGE)]
#[case(StatusCode::UNSUPPORTED_MEDIA_TYPE)]
#[case(StatusCode::INTERNAL_SERVER_ERROR)]
#[tokio::test]
async fn a_new_problem_is_the_api_platform_document_of_its_status(#[case] status: StatusCode) {
    let (actual, content_type, body) = body_of(Problem::new(status)).await;

    assert_eq!(actual, status);
    assert_eq!(content_type, PROBLEM_CONTENT_TYPE);
    assert_eq!(
        body,
        json!({
            "type": format!("/errors/{}", status.as_u16()),
            "title": TITLE_ERROR,
            "status": status.as_u16(),
            "detail": status.canonical_reason().unwrap(),
        })
    );
}

#[rstest]
#[case(StatusCode::NOT_FOUND, "Not Found")]
#[case(StatusCode::BAD_REQUEST, "Bad Request")]
#[tokio::test]
async fn a_blank_problem_has_the_canonical_title(#[case] status: StatusCode, #[case] title: &str) {
    let (_actual, _content_type, body) = body_of(Problem::blank(status)).await;

    assert_eq!(
        body,
        json!({"type": TYPE_BLANK, "title": title, "status": status.as_u16(), "detail": title})
    );
}

#[test]
fn a_status_without_a_reason_phrase_gets_a_placeholder_title() {
    let status = StatusCode::from_u16(599).unwrap();

    assert_eq!(Problem::blank(status).title, "Unknown");
}

#[test]
fn a_code_is_kept_for_graphql_and_never_serialized() {
    let problem = Problem::new(StatusCode::CONFLICT).with_code("CONFLICT");

    assert_eq!(problem.code(), Some("CONFLICT"));
    assert_eq!(
        serde_json::to_value(&problem).unwrap(),
        json!({"type": "/errors/409", "title": TITLE_ERROR, "status": 409, "detail": "Conflict"})
    );
}

#[test]
fn a_translated_problem_names_its_entry_until_it_is_rendered() {
    let problem = Problem::translated(
        StatusCode::CONFLICT,
        "error.x",
        vec![("name", Arg::from("a"))],
    );

    assert_eq!(problem.detail.as_deref(), Some("error.x"));
    let translation = problem.translation().unwrap();
    assert_eq!(translation.key, "error.x");
    assert!(!translation.title_too);
    assert!(
        problem
            .into_response()
            .extensions()
            .get::<Problem>()
            .is_some()
    );
}

#[test]
fn a_problem_without_text_to_translate_carries_no_extension() {
    let response = Problem::new(StatusCode::CONFLICT).into_response();

    assert!(response.extensions().get::<Problem>().is_none());
}

#[tokio::test]
async fn not_found_uses_the_translated_text_for_title_and_detail() {
    let problem = Problem::not_found();

    assert_eq!(problem.title, "error.not.found.http");
    assert_eq!(problem.detail.as_deref(), Some("error.not.found.http"));
    assert!(problem.translation().unwrap().title_too);
    assert_eq!(problem.status, 404);
}

#[tokio::test]
async fn too_large_is_the_413_problem() {
    let (status, _content_type, body) = body_of(Problem::too_large()).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["detail"], "Request body too large.");
    assert_eq!(body["type"], "/errors/413");
}

#[tokio::test]
async fn the_detail_is_serialized_when_set() {
    let problem = Problem::new(StatusCode::NOT_FOUND).with_detail("gone");

    let (_status, _content_type, body) = body_of(problem).await;

    assert_eq!(
        body,
        json!({"type": "/errors/404", "title": TITLE_ERROR, "status": 404, "detail": "gone"})
    );
}

#[tokio::test]
async fn an_invalid_status_is_answered_as_an_internal_error() {
    let mut problem = Problem::new(StatusCode::NOT_FOUND);
    problem.status = 0;

    let (status, content_type, _body) = body_of(problem).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(content_type, PROBLEM_CONTENT_TYPE);
}

#[tokio::test]
async fn validation_failed_sorts_by_path_then_code() {
    let problem = Problem::validation_failed(vec![
        violation("name", "length"),
        violation("itemsPerPage", "range"),
        violation("name", "does_not_contain"),
    ]);

    let (status, content_type, body) = body_of(problem).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(content_type, PROBLEM_CONTENT_TYPE);
    assert_eq!(
        body,
        json!({
            "type": "/errors/422",
            "title": TITLE_ERROR,
            "status": 422,
            "detail": "itemsPerPage: itemsPerPage is invalid\nname: name is invalid\nname: name is invalid",
            "violations": [
                {"propertyPath": "itemsPerPage", "message": "itemsPerPage is invalid", "code": "range"},
                {"propertyPath": "name", "message": "name is invalid", "code": "does_not_contain"},
                {"propertyPath": "name", "message": "name is invalid", "code": "length"},
            ],
        })
    );
}

#[tokio::test]
async fn dependency_unavailable_joins_the_messages() {
    let failure = |dependency: &str, message: &str| DependencyFailure {
        dependency: dependency.to_owned(),
        message: message.to_owned(),
    };
    let problem = Problem::dependency_unavailable(vec![
        failure("database", "Database is not working"),
        failure("cache", "Cache is not working"),
    ]);

    let (status, content_type, body) = body_of(problem).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(content_type, PROBLEM_CONTENT_TYPE);
    assert_eq!(
        body,
        json!({
            "type": TYPE_DEPENDENCY_UNAVAILABLE,
            "title": TITLE_ERROR,
            "status": 500,
            "detail": "Database is not working; Cache is not working",
            "failures": [
                {"dependency": "database", "message": "Database is not working"},
                {"dependency": "cache", "message": "Cache is not working"},
            ],
        })
    );
}

#[test]
fn a_problem_stays_below_256_bytes() {
    assert!(size_of::<Problem>() < 256);
}

#[derive(Debug)]
struct Chained {
    message: &'static str,
    source: Option<Box<Self>>,
}

impl fmt::Display for Chained {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for Chained {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| -> &(dyn std::error::Error + 'static) { source })
    }
}

fn chain() -> Chained {
    Chained {
        message: "query failed",
        source: Some(Box::new(Chained {
            message: "SELECT secret FROM t",
            source: None,
        })),
    }
}

#[tokio::test]
async fn an_internal_problem_hides_the_cause_and_logs_the_chain_once() {
    let (recorder, _guard) = LogRecorder::install();

    let response = Problem::internal(&chain()).into_response();

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        bytes,
        r#"{"type":"/errors/500","title":"An error occurred","status":500,"detail":"Internal Server Error"}"#
    );
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    let line = lines.first().unwrap();
    assert_eq!(line.level, Level::ERROR);
    assert_eq!(line.message, "request failed");
    assert_eq!(
        line.field("error"),
        Some("query failed: SELECT secret FROM t")
    );
}

#[test]
fn a_rejection_with_a_client_status_keeps_status_and_text() {
    let (recorder, _guard) = LogRecorder::install();

    let problem = Problem::rejection(StatusCode::BAD_REQUEST, "bad input", &chain());

    assert_eq!(
        problem,
        Problem::new(StatusCode::BAD_REQUEST).with_detail("bad input")
    );
    assert_eq!(recorder.lines().len(), 0);
}

#[test]
fn a_rejection_with_a_server_status_is_an_internal_problem() {
    let (recorder, _guard) = LogRecorder::install();

    let problem = Problem::rejection(StatusCode::INTERNAL_SERVER_ERROR, "driver text", &chain());

    assert_eq!(problem, Problem::new(StatusCode::INTERNAL_SERVER_ERROR));
    assert_eq!(recorder.lines().len(), 1);
}

#[derive(Debug, Validate)]
struct Inner {
    #[validate(length(min = 1, message = "Too short."))]
    display_name: String,
}

#[derive(Debug, Validate)]
struct Outer {
    #[validate(range(min = 1))]
    items_per_page: i32,
    #[validate(nested)]
    inner: Inner,
    #[validate(nested)]
    list: Vec<Inner>,
}

fn invalid_outer() -> Outer {
    let inner = || Inner {
        display_name: String::new(),
    };
    Outer {
        items_per_page: 0,
        inner: inner(),
        list: vec![
            Inner {
                display_name: "ok".to_owned(),
            },
            inner(),
        ],
    }
}

#[test]
fn validator_errors_become_sorted_camel_case_violations() {
    let errors = invalid_outer().validate().unwrap_err();

    let problem = Problem::from(errors);

    assert_eq!(problem.status, 422);
    assert_eq!(problem.r#type, "/errors/422");
    let paths: Vec<_> = problem
        .violations
        .iter()
        .map(|violation| {
            (
                violation.property_path.as_str(),
                violation.code.as_deref().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        paths,
        vec![
            ("inner.displayName", "length"),
            ("itemsPerPage", "range"),
            ("list[1].displayName", "length"),
        ]
    );
}

#[test]
fn a_violation_uses_the_validator_message_or_falls_back_to_the_code() {
    let problem = Problem::from(invalid_outer().validate().unwrap_err());

    let messages: Vec<_> = problem
        .violations
        .iter()
        .map(|violation| violation.message.as_str())
        .collect();

    assert_eq!(messages, vec!["Too short.", "range", "Too short."]);
}

#[rstest]
#[case("name", "name")]
#[case("items_per_page", "itemsPerPage")]
#[case("a_b_c", "aBC")]
#[case("", "")]
fn property_paths_are_camel_case(#[case] snake: &str, #[case] camel: &str) {
    assert_eq!(camel_case(snake), camel);
}

#[derive(Debug)]
struct NotFound;

impl fmt::Display for NotFound {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("not found")
    }
}

impl std::error::Error for NotFound {}

impl From<NotFound> for Problem {
    fn from(_error: NotFound) -> Self {
        Self::new(StatusCode::NOT_FOUND).with_detail("it is gone")
    }
}

#[test]
fn a_handler_error_converts_with_its_own_mapping() {
    let (recorder, _guard) = LogRecorder::install();

    let problem = Problem::from(BusError::Handler(NotFound));

    assert_eq!(
        problem,
        Problem::new(StatusCode::NOT_FOUND).with_detail("it is gone")
    );
    assert_eq!(recorder.lines().len(), 0);
}

#[test]
fn a_missing_handler_is_an_internal_problem() {
    let (recorder, _guard) = LogRecorder::install();

    let problem = Problem::from(BusError::<NotFound>::NotRegistered { message: "Ping" });

    assert_eq!(problem, Problem::new(StatusCode::INTERNAL_SERVER_ERROR));
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines.first().unwrap().field("error"),
        Some("no handler is registered for `Ping`")
    );
}

#[test]
fn the_detail_of_a_422_has_one_line_per_violation() {
    let lines = violation_lines(&[violation("a", "x"), violation("b", "y")]);

    assert_eq!(lines, "a: a is invalid\nb: b is invalid");
}

#[rstest]
#[case(400)]
#[case(401)]
#[case(403)]
#[case(404)]
#[case(405)]
#[case(406)]
#[case(409)]
#[case(410)]
#[case(413)]
#[case(415)]
#[case(422)]
#[case(423)]
#[case(428)]
#[case(429)]
#[case(500)]
#[case(501)]
#[case(502)]
#[case(503)]
#[case(504)]
fn every_status_the_service_answers_with_has_its_error_type(#[case] status: u16) {
    assert_eq!(error_type(status), format!("/errors/{status}"));
}

#[test]
fn another_status_is_typed_about_blank() {
    assert_eq!(error_type(418), "about:blank");
}

#[test]
fn a_problem_without_a_translation_drops_nothing_when_it_has_none() {
    let plain = Problem::new(StatusCode::CONFLICT).without_translation();
    let translated =
        Problem::translated(StatusCode::CONFLICT, "error.x", Vec::new()).without_translation();

    assert!(plain.translation().is_none());
    assert!(translated.translation().is_none());
}

#[test]
fn a_violation_without_a_code_serializes_a_null_code() {
    let violation = Violation {
        property_path: "users".to_owned(),
        message: "batch.empty".to_owned(),
        code: None,
    };

    let value = serde_json::to_value(&violation).unwrap();

    assert_eq!(
        value,
        json!({"propertyPath": "users", "message": "batch.empty", "code": null})
    );
}

#[test]
fn only_a_public_code_is_part_of_the_document() {
    let private = Problem::new(StatusCode::CONFLICT).with_code("PRIVATE");
    let public = Problem::new(StatusCode::TOO_MANY_REQUESTS).with_public_code("PUBLIC");

    assert_eq!(private.code(), Some("PRIVATE"));
    assert_eq!(private.public_code(), None);
    let private = serde_json::to_value(&private).unwrap();
    assert!(private.get("code").is_none());
    assert_eq!(public.code(), Some("PUBLIC"));
    assert_eq!(serde_json::to_value(&public).unwrap()["code"], "PUBLIC");
}

#[test]
fn a_wait_is_the_retry_after_header_in_whole_seconds_rounded_up() {
    let waited = |wait| {
        Problem::new(StatusCode::TOO_MANY_REQUESTS)
            .with_retry_after(wait)
            .into_response()
            .headers()[RETRY_AFTER]
            .clone()
    };

    assert_eq!(waited(std::time::Duration::ZERO), "1");
    assert_eq!(waited(std::time::Duration::from_millis(1_500)), "2");
    assert_eq!(waited(std::time::Duration::from_secs(2)), "2");
    assert_eq!(waited(std::time::Duration::from_nanos(2_000_000_001)), "3");
    assert!(
        !Problem::new(StatusCode::TOO_MANY_REQUESTS)
            .into_response()
            .headers()
            .contains_key(RETRY_AFTER)
    );
}
