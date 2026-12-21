use std::time::{Duration, UNIX_EPOCH};

use super::{AUTH_CODE_TTL, AuthorizationCode};
use crate::client::ClientId;
use crate::scope::Scope;
use crate::token::TokenId;

#[test]
fn the_lifetime_is_ten_minutes() {
    assert_eq!(AUTH_CODE_TTL, Duration::from_secs(600));
}

#[test]
fn a_new_code_is_not_revoked_and_expires_at_its_expiry() {
    let expiry = UNIX_EPOCH + Duration::from_secs(1_000);
    let code = AuthorizationCode::new(
        TokenId::parse("code").unwrap(),
        expiry,
        ClientId::parse("c").unwrap(),
        None,
        vec![Scope::Email],
    );

    assert!(!code.revoked);
    assert_eq!(code.user_identifier, None);
    assert!(!code.is_expired(expiry - Duration::from_secs(1)));
    assert!(code.is_expired(expiry));
}
