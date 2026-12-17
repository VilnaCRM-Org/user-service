use async_graphql::Value;
use axum::http::StatusCode;
use rstest::rstest;
use serde_json::json;

use super::{INTERNAL_MESSAGE, code_of, default_code, not_found, problem_to_error};
use crate::http::{Problem, Violation};

fn extension(error: &async_graphql::Error, name: &str) -> Option<Value> {
    error
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.get(name))
        .cloned()
}

fn violation(path: &str, code: &str) -> Violation {
    Violation {
        property_path: path.to_owned(),
        message: format!("{path} is invalid"),
        code: Some(code.to_owned()),
    }
}

#[test]
fn a_validation_problem_is_validation_failed_with_its_violations_and_status() {
    let problem =
        Problem::validation_failed(vec![violation("page", "range"), violation("id", "uuid")]);

    let error = problem_to_error(problem);

    assert_eq!(error.message, "id: id is invalid\npage: page is invalid");
    assert_eq!(
        extension(&error, "code"),
        Some(Value::String("VALIDATION_FAILED".to_owned()))
    );
    assert_eq!(extension(&error, "status"), Some(Value::from(422)));
    assert_eq!(
        extension(&error, "violations"),
        Some(
            Value::try_from(json!([
                {"propertyPath": "id", "message": "id is invalid", "code": "uuid"},
                {"propertyPath": "page", "message": "page is invalid", "code": "range"},
            ]))
            .unwrap()
        )
    );
}

#[test]
fn a_problem_without_detail_uses_its_title_as_message() {
    let error = problem_to_error(Problem::new(StatusCode::CONFLICT));

    assert_eq!(error.message, "An error occurred");
    assert_eq!(extension(&error, "violations"), None);
}

#[test]
fn a_code_of_the_problem_wins_over_the_code_of_its_status() {
    let problem = Problem::new(StatusCode::CONFLICT)
        .with_detail("taken")
        .with_code("EMAIL_ALREADY_REGISTERED");

    let error = problem_to_error(problem);

    assert_eq!(error.message, "taken");
    assert_eq!(
        extension(&error, "code"),
        Some(Value::String("EMAIL_ALREADY_REGISTERED".to_owned()))
    );
    assert_eq!(extension(&error, "status"), Some(Value::from(409)));
}

#[rstest]
#[case(400, "BAD_REQUEST")]
#[case(401, "UNAUTHORIZED")]
#[case(403, "FORBIDDEN")]
#[case(404, "NOT_FOUND")]
#[case(409, "CONFLICT")]
#[case(422, "UNPROCESSABLE_ENTITY")]
#[case(429, "TOO_MANY_REQUESTS")]
#[case(418, "CLIENT_ERROR")]
#[case(500, "INTERNAL_SERVER_ERROR")]
#[case(503, "INTERNAL_SERVER_ERROR")]
fn an_error_without_a_code_gets_the_code_of_its_status(
    #[case] status: u16,
    #[case] expected: &str,
) {
    assert_eq!(default_code(status), expected);
    let problem = Problem::new(StatusCode::from_u16(status).unwrap());
    assert_eq!(code_of(&problem), expected);
}

#[rstest]
#[case(StatusCode::INTERNAL_SERVER_ERROR)]
#[case(StatusCode::SERVICE_UNAVAILABLE)]
fn a_server_error_never_shows_its_detail(#[case] status: StatusCode) {
    let error = problem_to_error(Problem::new(status).with_detail("SELECT secret"));

    assert_eq!(error.message, INTERNAL_MESSAGE);
    assert_eq!(
        extension(&error, "status"),
        Some(Value::from(i32::from(status.as_u16())))
    );
}

#[test]
fn the_problem_travels_in_the_source_of_the_error() {
    let error = problem_to_error(Problem::new(StatusCode::NOT_FOUND));

    let source = error.source.unwrap();
    assert!(source.downcast_ref::<Problem>().is_some());
}

#[rstest]
#[case("/api/users/018f3c1e-7b7a-7c3e-8f6e-0123456789ab", "USER_NOT_FOUND")]
#[case("/api/other/1", "NOT_FOUND")]
fn a_missing_item_names_its_iri_and_has_a_code_by_its_kind(#[case] iri: &str, #[case] code: &str) {
    let problem = not_found(iri);

    assert_eq!(problem.status, 404);
    assert_eq!(code_of(&problem), code);
    let translation = problem.translation().unwrap();
    assert_eq!(translation.key, "error.not.found.graphql");
    assert_eq!(translation.args.len(), 1);
}

#[test]
fn a_violation_without_a_code_has_a_null_code() {
    let violation = Violation {
        property_path: "users".to_owned(),
        message: "batch.empty".to_owned(),
        code: None,
    };

    let error = problem_to_error(Problem::validation_failed(vec![violation]));

    let Some(Value::List(list)) = extension(&error, "violations") else {
        panic!("violations")
    };
    let Some(Value::Object(first)) = list.first() else {
        panic!("a violation")
    };
    assert_eq!(first.get("code"), Some(&Value::Null));
}
