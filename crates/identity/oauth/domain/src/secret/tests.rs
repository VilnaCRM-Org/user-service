use rstest::rstest;

use super::{ClientSecretHash, InvalidSecretHash};

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn a_digest_is_accepted_as_it_is() {
    assert_eq!(ClientSecretHash::parse(DIGEST).unwrap().as_str(), DIGEST);
}

#[rstest]
#[case::plain_secret("8897b24436ac63e457fbd7d0bd5b678686c0cb214ef92fa9e8464fc7")]
#[case::empty("")]
#[case::upper_case("0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef")]
#[case::not_hex("g123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")]
#[case::too_long("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0")]
fn anything_else_is_refused(#[case] value: &str) {
    assert_eq!(ClientSecretHash::parse(value), Err(InvalidSecretHash));
}

#[test]
fn the_debug_form_never_shows_the_digest() {
    let hash = ClientSecretHash::parse(DIGEST).unwrap();

    assert_eq!(format!("{hash:?}"), "ClientSecretHash(..)");
}

#[test]
fn the_error_does_not_name_the_text() {
    assert_eq!(
        InvalidSecretHash.to_string(),
        "a stored client secret is 64 lower-case hexadecimal characters"
    );
}

#[test]
fn the_bytes_of_a_digest_become_lower_case_hex() {
    let mut bytes = [0_u8; 32];
    bytes[0] = 0xab;
    bytes[31] = 0x0f;

    let hash = ClientSecretHash::from_digest(bytes);

    assert_eq!(
        hash.as_str(),
        "ab0000000000000000000000000000000000000000000000000000000000000f"
    );
    assert_eq!(ClientSecretHash::parse(hash.as_str()).unwrap(), hash);
}
