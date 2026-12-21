use proptest::prelude::*;
use rstest::rstest;

use super::{MAX_LENGTH, MIN_LENGTH, Password, PasswordViolation};

#[rstest]
#[case::minimum("Passw0rd")]
#[case::maximum_length(&format!("A1{}", "x".repeat(MAX_LENGTH - 2)))]
#[case::symbols("Pa55 word!?")]
#[case::multibyte_counts_characters("Aünïcödé1")]
fn accepts_a_password_that_satisfies_the_policy(#[case] value: &str) {
    let password = Password::parse(value).unwrap();

    assert_eq!(password.expose(), value);
}

#[rstest]
#[case::empty("", &[
    PasswordViolation::Length,
    PasswordViolation::MissingNumber,
    PasswordViolation::MissingUppercase,
])]
#[case::short_only("Pa55wor", &[PasswordViolation::Length])]
#[case::too_long(&format!("A1{}", "x".repeat(MAX_LENGTH - 1)), &[PasswordViolation::Length])]
#[case::no_digit("Password", &[PasswordViolation::MissingNumber])]
#[case::no_uppercase("passw0rd", &[PasswordViolation::MissingUppercase])]
#[case::no_digit_no_uppercase("password", &[
    PasswordViolation::MissingNumber,
    PasswordViolation::MissingUppercase,
])]
#[case::short_and_no_uppercase("pass1", &[
    PasswordViolation::Length,
    PasswordViolation::MissingUppercase,
])]
#[case::non_ascii_upper_is_not_enough("ÜÜÜÜÜÜÜ1", &[PasswordViolation::MissingUppercase])]
#[case::non_ascii_digit_is_not_enough("Passwörd٣", &[PasswordViolation::MissingNumber])]
fn reports_every_broken_rule_in_the_php_order(
    #[case] value: &str,
    #[case] expected: &[PasswordViolation],
) {
    let error = Password::parse(value).unwrap_err();

    assert_eq!(error.violations(), expected);
}

#[test]
fn counts_characters_and_not_bytes_at_both_limits() {
    let eight_characters = "A1ÜÜÜÜÜÜ";
    let sixty_four_characters = format!("A1{}", "ü".repeat(MAX_LENGTH - 2));
    let sixty_five_characters = format!("A1{}", "ü".repeat(MAX_LENGTH - 1));

    assert!(eight_characters.len() > MIN_LENGTH);
    assert!(Password::parse(eight_characters).is_ok());
    assert!(Password::parse(&sixty_four_characters).is_ok());
    assert!(Password::parse(&sixty_five_characters).is_err());
}

#[rstest]
#[case(PasswordViolation::Length, "password.invalid.length")]
#[case(PasswordViolation::MissingNumber, "password.missing.number")]
#[case(PasswordViolation::MissingUppercase, "password.missing.uppercase")]
fn names_the_php_message_keys(#[case] violation: PasswordViolation, #[case] key: &str) {
    assert_eq!(violation.message_key(), key);
}

#[test]
fn lists_the_message_keys_of_the_violations() {
    let error = Password::parse("short").unwrap_err();

    assert_eq!(
        error.message_keys(),
        vec![
            "password.invalid.length",
            "password.missing.number",
            "password.missing.uppercase"
        ]
    );
    assert_eq!(error.to_string(), "the password breaks the password policy");
}

#[test]
fn never_prints_the_password() {
    let password = Password::parse("Passw0rd").unwrap();

    assert_eq!(format!("{password:?}"), "Password(<redacted>)");
}

proptest! {
    #[test]
    fn a_password_is_valid_exactly_when_no_rule_is_broken(value in "\\PC{0,80}") {
        let length = value.chars().count();
        let expected_valid = (MIN_LENGTH..=MAX_LENGTH).contains(&length)
            && value.chars().any(|c| c.is_ascii_digit())
            && value.chars().any(|c| c.is_ascii_uppercase());

        prop_assert_eq!(Password::parse(&value).is_ok(), expected_valid);
    }
}
