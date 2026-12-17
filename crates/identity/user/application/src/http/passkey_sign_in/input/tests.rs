use serde_json::json;
use shared_application::http::problem::Violation;

use super::{check_complete, check_options};
use crate::http::create_user::input::{CODE_BLANK, CODE_EMAIL};
use crate::http::passkey_sign_up::input::CODE_TOO_FEW;

/// `(path, message, code)` of every violation.
fn rows(result: Result<(), Vec<Violation>>) -> Vec<(String, String, String)> {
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
fn an_address_passes_the_first_step() {
    assert!(check_options("ann@example.com").is_ok());
}

#[test]
fn a_blank_or_malformed_address_breaks_the_first_step() {
    assert_eq!(
        rows(check_options("")),
        vec![row("email", "not.blank", CODE_BLANK)]
    );
    assert_eq!(
        rows(check_options("not-an-email")),
        vec![row("email", "email.invalid", CODE_EMAIL)]
    );
}

#[test]
fn a_challenge_and_a_credential_pass_the_second_step() {
    assert!(check_complete("challenge", &json!({"id": "x"})).is_ok());
}

#[test]
fn a_blank_challenge_and_an_empty_credential_break_the_second_step() {
    assert_eq!(
        rows(check_complete("", &json!({}))),
        vec![
            row("challengeId", "not.blank", CODE_BLANK),
            row("credential", "count.min?limit=1", CODE_TOO_FEW),
        ]
    );
}
