use rstest::rstest;

use super::{MAX_GRAPHQL, MAX_REST, check};

fn messages(email: &str, max: usize) -> Vec<(String, String)> {
    check(email, max)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|violation| (violation.message, violation.code))
        .collect()
}

#[rstest]
#[case("reset@example.com")]
#[case("a@b.co")]
fn an_address_passes(#[case] email: &str) {
    assert!(check(email, MAX_REST).is_ok());
}

#[test]
fn a_blank_address_is_not_blank_only() {
    assert_eq!(
        messages("", MAX_REST),
        vec![(
            "not.blank".to_owned(),
            "c1051bb4-d103-4f74-8988-acbcafc7fdc3".to_owned()
        )]
    );
}

#[rstest]
#[case("not-an-address")]
#[case(" reset@example.com")]
#[case("reset@example.com ")]
fn an_address_that_is_not_one_is_invalid(#[case] email: &str) {
    assert_eq!(
        messages(email, MAX_REST),
        vec![(
            "email.invalid".to_owned(),
            "bd79c0ab-ddba-46cc-a703-a7a4b08de310".to_owned()
        )]
    );
}

#[test]
fn the_rest_limit_is_254_and_its_message_names_it() {
    let at_limit = format!("{}@b.co", "a".repeat(MAX_REST - 5));
    assert_eq!(at_limit.chars().count(), MAX_REST);
    assert!(check(&at_limit, MAX_REST).is_ok());

    let over = format!("{}@b.co", "a".repeat(MAX_REST - 4));
    let found = messages(&over, MAX_REST);

    assert!(
        found.contains(&(
            "This value is too long. It should have 254 characters or less.".to_owned(),
            "d94b19cc-114f-4f44-9cc4-4138e80a87b9".to_owned()
        )),
        "{found:?}"
    );
}

#[test]
fn the_graphql_limit_is_255_and_its_message_is_the_catalogue_key() {
    let over = format!("{}@b.co", "a".repeat(MAX_GRAPHQL - 4));

    let found = messages(&over, MAX_GRAPHQL);

    assert!(
        found.contains(&(
            "length.max".to_owned(),
            "d94b19cc-114f-4f44-9cc4-4138e80a87b9".to_owned()
        )),
        "{found:?}"
    );
}

#[test]
fn every_violation_has_the_email_path() {
    let violations = check("", MAX_REST).unwrap_err();

    assert!(
        violations
            .iter()
            .all(|violation| violation.property_path == "email")
    );
}
