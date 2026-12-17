use std::time::Duration;

use rstest::rstest;
use shared_domain::Uuid;

use super::{BY_EMAIL_TTL, BY_ID_TTL, email_key, id_key};

#[test]
fn the_lifetimes_are_the_php_policy() {
    assert_eq!(BY_ID_TTL, Duration::from_secs(600));
    assert_eq!(BY_EMAIL_TTL, Duration::from_secs(300));
}

#[test]
fn the_id_key_is_user_dot_the_hyphenated_id() {
    let id = Uuid::from_uuid(uuid::Uuid::from_u128(
        0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
    ));

    assert_eq!(id_key(id), "user.01234567-89ab-cdef-0123-456789abcdef");
}

#[test]
fn the_email_key_is_the_sha256_of_the_lower_case_address() {
    assert_eq!(
        email_key("a@example.com"),
        "user.email.08168cd80dfd534ab0f10af10f1303fe00af2d43ab5c1432360d137f8197e17a"
    );
}

#[rstest]
#[case("A@Example.COM", "a@example.com")]
#[case("a@EXAMPLE.com", "a@example.com")]
fn the_email_key_ignores_ascii_case(#[case] email: &str, #[case] same_as: &str) {
    assert_eq!(email_key(email), email_key(same_as));
}

#[test]
fn only_ascii_letters_are_lowered_as_in_php() {
    assert_eq!(
        email_key("É@example.com"),
        "user.email.94c66910d907fce6dc0757dbb3f4cfb86b16c609bb49a59df6e6095fd28b2e96"
    );
    assert_ne!(email_key("É@example.com"), email_key("é@example.com"));
}
