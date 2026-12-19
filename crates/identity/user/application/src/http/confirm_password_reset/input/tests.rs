use rstest::rstest;

use super::{MAX_TEXT, check};
use crate::http::create_user::input::{CODE_BLANK, CODE_REGEX, CODE_TOO_LONG, CODE_TOO_SHORT};

const GOOD: &str = "passWORD1";

fn found(token: &str, password: &str) -> Vec<(String, String, String)> {
    check(token, password)
        .unwrap_err()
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

fn entry(path: &str, message: &str, code: &str) -> (String, String, String) {
    (path.to_owned(), message.to_owned(), code.to_owned())
}

#[test]
fn a_token_and_a_compliant_password_pass() {
    assert!(check("reset-token", GOOD).is_ok());
}

#[test]
fn the_longest_token_and_password_pass_the_length_rules() {
    assert!(check(&"t".repeat(MAX_TEXT), &format!("A1{}", "a".repeat(62))).is_ok());
}

#[test]
fn a_blank_token_is_blank() {
    assert_eq!(found("", GOOD), [entry("token", "not.blank", CODE_BLANK)]);
}

#[test]
fn a_token_over_255_characters_is_too_long() {
    assert_eq!(
        found(&"t".repeat(MAX_TEXT + 1), GOOD),
        [entry("token", "length.max", CODE_TOO_LONG)]
    );
}

#[test]
fn a_blank_password_is_blank_and_nothing_else() {
    assert_eq!(
        found("reset-token", ""),
        [entry("newPassword", "not.blank", CODE_BLANK)]
    );
}

#[rstest]
#[case::short("pA1", "password.invalid.length", CODE_TOO_SHORT)]
#[case::no_digit("passWORDx", "password.missing.number", CODE_REGEX)]
#[case::no_upper("password1", "password.missing.uppercase", CODE_REGEX)]
fn a_password_that_breaks_a_rule_names_the_rule(
    #[case] password: &str,
    #[case] message: &str,
    #[case] code: &str,
) {
    assert_eq!(
        found("reset-token", password),
        [entry("newPassword", message, code)]
    );
}

#[test]
fn a_password_over_64_characters_breaks_the_length_policy() {
    assert_eq!(
        found("reset-token", &format!("A1{}", "a".repeat(63))),
        [entry(
            "newPassword",
            "password.invalid.length",
            CODE_TOO_LONG
        )]
    );
}

#[test]
fn a_password_over_255_characters_breaks_both_length_rules() {
    assert_eq!(
        found("reset-token", &format!("A1{}", "a".repeat(MAX_TEXT))),
        [
            entry("newPassword", "length.max", CODE_TOO_LONG),
            entry("newPassword", "password.invalid.length", CODE_TOO_LONG),
        ]
    );
}

#[test]
fn both_fields_are_checked_and_the_token_comes_first() {
    assert_eq!(
        found("", ""),
        [
            entry("token", "not.blank", CODE_BLANK),
            entry("newPassword", "not.blank", CODE_BLANK),
        ]
    );
}

#[test]
fn a_password_of_exactly_255_characters_breaks_only_the_password_policy() {
    assert_eq!(
        found("reset-token", &format!("A1{}", "a".repeat(MAX_TEXT - 2))),
        [entry(
            "newPassword",
            "password.invalid.length",
            CODE_TOO_LONG
        )]
    );
}
