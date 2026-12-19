use rstest::rstest;
use serde_json::json;
use shared_application::http::problem::Violation;

use super::{CODE_TOO_FEW, check_complete, check_options};
use crate::http::create_user::input::{CODE_BLANK, CODE_EMAIL, CODE_REGEX, CODE_TOO_LONG};

/// `(path, message, code)` of every violation.
fn paths(result: Result<(), Vec<Violation>>) -> Vec<(String, String, String)> {
    result
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|violation| {
            (
                violation.property_path,
                violation.message,
                violation.code.unwrap_or_default(),
            )
        })
        .collect()
}

fn row(path: &str, message: &str, code: &str) -> (String, String, String) {
    (path.to_owned(), message.to_owned(), code.to_owned())
}

#[test]
fn a_valid_first_step_passes() {
    assert!(check_options("ann@example.com", "AB", "").is_ok());
    assert!(check_options("ann@example.com", "AB", "Ann B").is_ok());
}

#[test]
fn the_first_step_reports_the_email_the_initials_and_the_display_name_together() {
    let long = "x".repeat(256);

    let found = paths(check_options("not-an-email", "1ab", &long));

    assert_eq!(
        found,
        vec![
            row("email", "email.invalid", CODE_EMAIL),
            row("initials", "initials.starts_with_number", CODE_REGEX),
            row("displayName", "length.max", CODE_TOO_LONG),
        ]
    );
}

#[test]
fn a_blank_email_and_blank_initials_are_blank() {
    let found = paths(check_options("", "", ""));

    assert_eq!(
        found,
        vec![
            row("email", "not.blank", CODE_BLANK),
            row("initials", "not.blank", CODE_BLANK),
        ]
    );
}

#[test]
fn a_valid_second_step_passes() {
    let credential = json!({"id": "x"});

    assert!(check_complete("challenge", &credential, "").is_ok());
    assert!(check_complete("challenge", &json!(["x"]), &"x".repeat(100)).is_ok());
}

#[test]
fn the_second_step_reports_every_broken_property() {
    let found = paths(check_complete(
        &"c".repeat(256),
        &json!({}),
        &"l".repeat(101),
    ));

    assert_eq!(
        found,
        vec![
            row("challengeId", "length.max", CODE_TOO_LONG),
            row("credential", "count.min?limit=1", CODE_TOO_FEW),
            row("label", "length.max?limit=100", CODE_TOO_LONG),
        ]
    );
}

#[test]
fn a_blank_challenge_is_blank_and_not_too_short() {
    let found = paths(check_complete("", &json!({"id": "x"}), ""));

    assert_eq!(found, vec![row("challengeId", "not.blank", CODE_BLANK)]);
}

#[rstest]
#[case(json!([]))]
#[case(json!({}))]
#[case(json!(null))]
#[case(json!("credential"))]
#[case(json!(7))]
#[case(json!(true))]
fn a_credential_without_members_is_too_small(#[case] credential: serde_json::Value) {
    let found = paths(check_complete("challenge", &credential, ""));

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "credential");
}

#[test]
fn a_display_name_and_a_challenge_of_exactly_255_characters_are_not_too_long() {
    let longest = "x".repeat(255);

    assert!(check_options("ann@example.com", "AB", &longest).is_ok());
    assert!(check_complete(&longest, &json!({"id": "x"}), "").is_ok());
}
