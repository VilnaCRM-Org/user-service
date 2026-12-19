use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::ClientId;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;

use super::token_of;
use crate::persistence::token_table::Checked;

#[test]
fn a_checked_row_is_an_access_token_that_is_not_revoked_unless_stored_so() {
    let row = Checked {
        id: TokenId::parse("token").unwrap(),
        expiry: UNIX_EPOCH + Duration::from_secs(5),
        user_identifier: Some("user@example.com".to_owned()),
        revoked: true,
        scopes: vec![Scope::Email],
        client: ClientId::parse("client").unwrap(),
    };

    let token = token_of(row);

    assert_eq!(token.id.as_str(), "token");
    assert!(token.revoked);
    assert_eq!(token.user_identifier.as_deref(), Some("user@example.com"));
    assert_eq!(token.scopes, vec![Scope::Email]);
    assert_eq!(token.client.as_str(), "client");
}
