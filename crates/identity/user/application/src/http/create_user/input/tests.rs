use rstest::rstest;

use super::{
    CODE_BLANK, CODE_EMAIL, CODE_REGEX, CODE_TAKEN, CODE_TOO_LONG, CODE_TOO_SHORT, RawRegistration,
    check,
};

fn raw(email: &str, initials: &str, password: &str) -> RawRegistration {
    RawRegistration {
        email: email.to_owned(),
        initials: initials.to_owned(),
        password: password.to_owned(),
        accepted_privacy_version: None,
    }
}

/// `(path, message, code)` of every violation, in the order of the check.
fn found(
    email: &str,
    initials: &str,
    password: &str,
    taken: bool,
) -> Vec<(String, String, String)> {
    check(&raw(email, initials, password), taken)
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

fn one(path: &str, message: &str, code: &str) -> Vec<(String, String, String)> {
    vec![(path.to_owned(), message.to_owned(), code.to_owned())]
}

#[test]
fn valid_input_is_accepted_as_written() {
    let valid = check(&raw("Test@Mail.com", "name surname", "passWORD1"), false).unwrap();

    assert_eq!(valid.email, "Test@Mail.com");
    assert_eq!(valid.initials.as_str(), "name surname");
    assert_eq!(valid.password.expose(), "passWORD1");
}

#[test]
fn an_empty_body_breaks_the_not_blank_rule_three_times() {
    let violations = found("", "", "", false);

    assert_eq!(violations.len(), 3);
    for (path, message, code) in &violations {
        assert!(["email", "initials", "password"].contains(&path.as_str()));
        assert_eq!(message, "not.blank");
        assert_eq!(code, CODE_BLANK);
    }
}

#[rstest]
#[case("test")]
#[case("a@")]
#[case("@b.co")]
#[case(" a@b.co")]
#[case("a@b.co ")]
#[case("a b@c.de")]
fn an_address_that_is_not_one_breaks_the_email_rule(#[case] email: &str) {
    assert_eq!(
        found(email, "name", "passWORD1", false),
        one("email", "email.invalid", CODE_EMAIL)
    );
}

#[test]
fn an_address_of_more_than_255_characters_that_is_no_address_breaks_the_email_rule_first() {
    let email = "a".repeat(300);

    let violations = found(&email, "name", "passWORD1", false);

    assert_eq!(
        violations,
        [
            (
                "email".to_owned(),
                "email.invalid".to_owned(),
                CODE_EMAIL.to_owned()
            ),
            (
                "email".to_owned(),
                "length.max".to_owned(),
                CODE_TOO_LONG.to_owned()
            ),
        ]
    );
}

#[test]
fn a_taken_address_breaks_the_unique_rule_next_to_the_other_rules() {
    assert_eq!(
        found("a@b.co", "name", "passWORD1", true),
        one("email", "email.not.unique", CODE_TAKEN)
    );
    let both = found("a@b.co", "name", "password1", true);
    assert_eq!(both.len(), 2);
    assert!(both.contains(&(
        "email".to_owned(),
        "email.not.unique".to_owned(),
        CODE_TAKEN.to_owned()
    )));
}

#[test]
fn a_blank_address_is_never_reported_as_taken_by_the_blank_rule_itself() {
    assert_eq!(
        found("", "name", "passWORD1", false),
        one("email", "not.blank", CODE_BLANK)
    );
}

#[rstest]
#[case(" ", "initials.spaces", CODE_REGEX)]
#[case("   \t", "initials.spaces", CODE_REGEX)]
#[case("1abc", "initials.starts_with_number", CODE_REGEX)]
fn initials_break_their_rules(#[case] initials: &str, #[case] message: &str, #[case] code: &str) {
    assert_eq!(
        found("a@b.co", initials, "passWORD1", false),
        one("initials", message, code)
    );
}

#[test]
fn initials_that_are_a_digit_break_only_the_number_rule() {
    assert_eq!(
        found("a@b.co", "1", "passWORD1", false),
        one("initials", "initials.starts_with_number", CODE_REGEX)
    );
}

#[test]
fn initials_of_more_than_255_characters_break_both_length_rules() {
    let violations = found("a@b.co", &"a".repeat(256), "passWORD1", false);

    assert_eq!(violations.len(), 2);
    assert!(
        violations
            .iter()
            .all(|(path, _, code)| path == "initials" && code == CODE_TOO_LONG)
    );
    assert!(
        violations
            .iter()
            .any(|(_, message, _)| message == "initials.invalid.length")
    );
}

#[rstest]
#[case("password1", "password.missing.uppercase", CODE_REGEX)]
#[case("passWORD", "password.missing.number", CODE_REGEX)]
#[case("pAss1", "password.invalid.length", CODE_TOO_SHORT)]
fn passwords_break_their_rules(#[case] password: &str, #[case] message: &str, #[case] code: &str) {
    assert_eq!(
        found("a@b.co", "name", password, false),
        one("password", message, code)
    );
}

#[test]
fn a_password_of_65_characters_is_too_long() {
    let password = format!("A1{}", "a".repeat(63));

    assert_eq!(
        found("a@b.co", "name", &password, false),
        one("password", "password.invalid.length", CODE_TOO_LONG)
    );
}

#[test]
fn a_short_password_without_digit_and_capital_breaks_all_three_rules() {
    let violations = found("a@b.co", "name", "pass", false);

    assert_eq!(violations.len(), 3);
    assert!(violations.iter().all(|(path, _, _)| path == "password"));
}

#[test]
fn a_password_of_more_than_255_characters_breaks_both_length_rules() {
    let password = format!("A1{}", "a".repeat(300));

    let violations = found("a@b.co", "name", &password, false);

    assert_eq!(violations.len(), 2);
    assert!(violations.iter().all(|(_, _, code)| code == CODE_TOO_LONG));
}

#[test]
fn an_address_of_exactly_255_characters_is_not_too_long() {
    let email = format!("{}@b.co", "a".repeat(250));
    assert_eq!(email.chars().count(), 255);

    let violations = check(&raw(&email, "name", "passWORD1"), false)
        .err()
        .unwrap_or_default();

    assert!(
        violations
            .iter()
            .all(|violation| violation.code.as_deref() != Some(CODE_TOO_LONG)),
        "{violations:?}"
    );
}

#[test]
fn a_password_of_exactly_255_characters_breaks_only_the_password_policy() {
    let password = format!("A1{}", "a".repeat(253));

    let violations = found("a@b.co", "name", &password, false);

    assert_eq!(
        violations,
        one("password", "password.invalid.length", CODE_TOO_LONG)
    );
}
