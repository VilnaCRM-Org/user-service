use proptest::prelude::*;
use rstest::rstest;

use super::{Initials, InitialsViolation, MAX_LENGTH};

#[rstest]
#[case::plain("AB")]
#[case::single_letter("J")]
#[case::inner_digit("A1")]
#[case::inner_spaces("J D")]
#[case::leading_space_then_text(" JD")]
#[case::unicode_digit_is_not_a_digit("٣A")]
#[case::non_ascii_space_counts_as_text("\u{00A0}")]
#[case::maximum_length(&"A".repeat(MAX_LENGTH))]
fn accepts_initials_that_satisfy_the_policy(#[case] value: &str) {
    let initials = Initials::parse(value).unwrap();

    assert_eq!(initials.as_str(), value);
    assert_eq!(initials.to_string(), value);
}

#[rstest]
#[case::empty("", &[InitialsViolation::OnlySpaces])]
#[case::spaces("   ", &[InitialsViolation::OnlySpaces])]
#[case::every_pcre_space(" \t\n\u{0B}\u{0C}\r", &[InitialsViolation::OnlySpaces])]
#[case::leading_digit("1AB", &[InitialsViolation::StartsWithNumber])]
#[case::too_long(&"A".repeat(MAX_LENGTH + 1), &[InitialsViolation::TooLong])]
#[case::too_long_and_digit(&format!("1{}", "A".repeat(MAX_LENGTH)), &[
    InitialsViolation::TooLong,
    InitialsViolation::StartsWithNumber,
])]
#[case::too_long_spaces(&" ".repeat(MAX_LENGTH + 1), &[
    InitialsViolation::TooLong,
    InitialsViolation::OnlySpaces,
])]
fn reports_every_broken_rule_in_the_php_order(
    #[case] value: &str,
    #[case] expected: &[InitialsViolation],
) {
    let error = Initials::parse(value).unwrap_err();

    assert_eq!(error.violations(), expected);
}

#[test]
fn counts_characters_and_not_bytes() {
    let at_the_limit = "Ü".repeat(MAX_LENGTH);

    assert!(Initials::parse(&at_the_limit).is_ok());
    assert!(Initials::parse(&format!("{at_the_limit}Ü")).is_err());
}

#[rstest]
#[case(InitialsViolation::TooLong, "initials.invalid.length")]
#[case(InitialsViolation::StartsWithNumber, "initials.starts_with_number")]
#[case(InitialsViolation::OnlySpaces, "initials.spaces")]
fn names_the_php_message_keys(#[case] violation: InitialsViolation, #[case] key: &str) {
    assert_eq!(violation.message_key(), key);
}

#[test]
fn lists_the_message_keys_of_the_violations() {
    let error = Initials::parse("1").unwrap_err();

    assert_eq!(error.message_keys(), vec!["initials.starts_with_number"]);
    assert_eq!(error.to_string(), "the initials break the initials policy");
}

proptest! {
    #[test]
    fn initials_are_valid_exactly_when_no_rule_is_broken(value in "\\PC{0,300}") {
        let expected_valid = value.chars().count() <= MAX_LENGTH
            && !value.starts_with(|c: char| c.is_ascii_digit())
            && value.chars().any(|c| !matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r'));

        prop_assert_eq!(Initials::parse(&value).is_ok(), expected_valid);
    }
}
