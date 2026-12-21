use rstest::rstest;

use super::AvatarKey;

#[rstest]
#[case::digits("00000000000000000000000000000000.webp")]
#[case::letters("abcdefabcdefabcdefabcdefabcdefab.webp")]
#[case::mixed("0123456789abcdef0123456789abcdef.webp")]
fn accepts_a_key(#[case] value: &str) {
    let key = AvatarKey::parse(value).unwrap();

    assert_eq!(key.as_str(), value);
    assert_eq!(key.to_string(), value);
}

#[rstest]
#[case::empty("")]
#[case::no_suffix("0123456789abcdef0123456789abcdef")]
#[case::other_suffix("0123456789abcdef0123456789abcdef.png")]
#[case::short("0123456789abcdef0123456789abcde.webp")]
#[case::long("0123456789abcdef0123456789abcdef0.webp")]
#[case::upper_case("0123456789ABCDEF0123456789ABCDEF.webp")]
#[case::not_hex("0123456789abcdef0123456789abcdeg.webp")]
#[case::path("../123456789abcdef0123456789abcdef.webp")]
#[case::prefix("avatars/0123456789abcdef0123456789abcdef.webp")]
#[case::trailing_text("0123456789abcdef0123456789abcdef.webp ")]
fn rejects_everything_else(#[case] value: &str) {
    let error = AvatarKey::parse(value).unwrap_err();

    assert_eq!(error.value, value);
    assert_eq!(error.to_string(), format!("`{value}` is not an avatar key"));
}

#[test]
fn a_key_made_from_an_identifier_has_the_key_form() {
    let id = shared_domain::Uuid::from_uuid(uuid::Uuid::from_u128(0xABCD));

    let key = AvatarKey::from_uuid(id);

    assert_eq!(key.as_str(), "0000000000000000000000000000abcd.webp");
    assert_eq!(AvatarKey::parse(key.as_str()).unwrap(), key);
}
