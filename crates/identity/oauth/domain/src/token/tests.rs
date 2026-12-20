use std::time::{Duration, UNIX_EPOCH};

use rstest::rstest;

use super::{
    ACCESS_TOKEN_TTL, AccessToken, InvalidTokenId, REFRESH_TOKEN_TTL, RefreshToken, TokenId,
};
use shared_domain::Uuid;

use crate::client::ClientId;
use crate::scope::Scope;

fn id(value: &str) -> TokenId {
    TokenId::parse(value).unwrap()
}

#[test]
fn the_lifetimes_are_those_of_the_php_configuration() {
    assert_eq!(ACCESS_TOKEN_TTL, Duration::from_secs(3_600));
    assert_eq!(REFRESH_TOKEN_TTL, Duration::from_hours(720));
}

#[rstest]
#[case::hex(&"ab12".repeat(20))]
#[case::readable("a-b_c.d")]
#[case::one_character("x")]
fn accepts_a_token_id(#[case] value: &str) {
    let token_id = TokenId::parse(value).unwrap();

    assert_eq!(token_id.as_str(), value);
    assert_eq!(token_id.to_string(), value);
}

#[rstest]
#[case::empty("")]
#[case::too_long(&"a".repeat(81))]
#[case::space("a b")]
#[case::slash("a/b")]
fn rejects_every_other_token_id(#[case] value: &str) {
    assert_eq!(
        TokenId::parse(value).unwrap_err(),
        InvalidTokenId {
            value: value.to_owned()
        }
    );
}

#[test]
fn the_longest_token_id_has_80_characters() {
    assert!(TokenId::parse(&"a".repeat(80)).is_ok());
}

#[test]
fn a_new_access_token_is_not_revoked_and_expires_at_its_expiry() {
    let expiry = UNIX_EPOCH + Duration::from_secs(1_000);
    let token = AccessToken::new(
        id("t"),
        expiry,
        ClientId::parse("c").unwrap(),
        Some("user@example.com".to_owned()),
        vec![Scope::Email],
    );

    assert!(!token.revoked);
    assert!(!token.is_expired(expiry - Duration::from_secs(1)));
    assert!(token.is_expired(expiry));
    assert!(token.is_expired(expiry + Duration::from_secs(1)));
}

#[test]
fn a_new_refresh_token_is_not_revoked_and_expires_at_its_expiry() {
    let expiry = UNIX_EPOCH + Duration::from_secs(1_000);
    let token = RefreshToken::new(id("r"), expiry, Some(id("t")));

    assert!(!token.revoked);
    assert_eq!(token.access_token, Some(id("t")));
    assert!(!token.is_expired(expiry - Duration::from_secs(1)));
    assert!(token.is_expired(expiry));
}

#[test]
fn a_refresh_token_carries_the_code_it_came_from() {
    let expiry = UNIX_EPOCH + Duration::from_secs(1_000);
    let token = RefreshToken::new(id("r"), expiry, None);

    assert_eq!(token.authorization_code, None);
    assert_eq!(
        token
            .with_authorization_code(Some(id("c")))
            .authorization_code,
        Some(id("c"))
    );
}

#[test]
fn an_identifier_from_two_uuids_has_the_form_and_64_characters() {
    let id = TokenId::from_uuids(
        Uuid::parse("0190a8c3-1c3e-7b2a-9f10-5d4e6a7b8c9d").unwrap(),
        Uuid::parse("0190a8c3-1c3e-7b2a-9f10-5d4e6a7b8c9e").unwrap(),
    );

    assert_eq!(id.as_str().len(), 64);
    assert_eq!(TokenId::parse(id.as_str()), Ok(id));
}
