use proptest::prelude::*;
use rstest::rstest;

use super::{InvalidEmail, MAX_EMAIL_LENGTH, NormalizedEmail};

#[rstest]
#[case::padded_and_capitals("  John.Doe@Example.COM \t", "john.doe@example.com")]
#[case::already_canonical("a@b.co", "a@b.co")]
#[case::plus_tag("user+tag@example.org", "user+tag@example.org")]
#[case::symbols("!#$%&'*+/=?^_`{|}~-@x.y", "!#$%&'*+/=?^_`{|}~-@x.y")]
#[case::no_dot_in_domain("root@localhost", "root@localhost")]
#[case::hyphen_inside_label("a@my-host.example", "a@my-host.example")]
fn builds_the_trimmed_lower_case_form(#[case] input: &str, #[case] expected: &str) {
    let email = NormalizedEmail::parse(input).unwrap();

    assert_eq!(email.as_str(), expected);
    assert_eq!(email.to_string(), expected);
}

#[rstest]
#[case::empty("")]
#[case::blank("   ")]
#[case::no_at("example.com")]
#[case::empty_local("@example.com")]
#[case::empty_domain("a@")]
#[case::two_ats("a@b@c.com")]
#[case::space_inside("a b@example.com")]
#[case::bad_local_char("a(b@example.com")]
#[case::non_ascii_local("jörg@example.com")]
#[case::leading_dot_label("a@.example.com")]
#[case::trailing_dot("a@example.com.")]
#[case::double_dot("a@example..com")]
#[case::leading_hyphen("a@-example.com")]
#[case::trailing_hyphen("a@example-.com")]
#[case::underscore_in_domain("a@exa_mple.com")]
fn rejects_what_is_not_an_address(#[case] input: &str) {
    let error = NormalizedEmail::parse(input).unwrap_err();

    assert_eq!(
        error,
        InvalidEmail {
            value: input.to_owned()
        }
    );
    assert_eq!(
        error.to_string(),
        format!("`{input}` is not a valid e-mail address")
    );
}

#[test]
fn the_domain_labels_are_at_most_63_characters() {
    let label = "a".repeat(63);
    assert!(NormalizedEmail::parse(&format!("a@{label}.com")).is_ok());

    let label = "a".repeat(64);
    assert!(NormalizedEmail::parse(&format!("a@{label}.com")).is_err());
}

#[test]
fn the_address_is_at_most_255_characters() {
    let domain = "@example.com";
    let fits = format!("{}{domain}", "a".repeat(MAX_EMAIL_LENGTH - domain.len()));
    assert!(NormalizedEmail::parse(&fits).is_ok());

    let too_long = format!(
        "{}{domain}",
        "a".repeat(MAX_EMAIL_LENGTH - domain.len() + 1)
    );
    assert!(NormalizedEmail::parse(&too_long).is_err());
}

#[test]
fn an_invalid_address_is_rejected_before_it_is_lower_cased() {
    let error = NormalizedEmail::parse("  Not An Address  ").unwrap_err();

    assert_eq!(error.value, "  Not An Address  ");
}

#[test]
fn equal_after_normalisation_means_equal() {
    assert_eq!(
        NormalizedEmail::parse(" A@B.C ").unwrap(),
        NormalizedEmail::parse("a@b.c").unwrap()
    );
}

proptest! {
    #[test]
    fn normalising_twice_changes_nothing(
        local in "[A-Za-z0-9._%+-]{1,20}",
        domain in "[A-Za-z0-9]{1,10}(\\.[A-Za-z]{2,5}){0,2}",
        pad in "[ \t]{0,3}",
    ) {
        let once = NormalizedEmail::parse(&format!("{pad}{local}@{domain}{pad}")).unwrap();
        let twice = NormalizedEmail::parse(once.as_str()).unwrap();

        prop_assert_eq!(once.as_str(), once.as_str().to_lowercase());
        prop_assert_eq!(once, twice);
    }
}
