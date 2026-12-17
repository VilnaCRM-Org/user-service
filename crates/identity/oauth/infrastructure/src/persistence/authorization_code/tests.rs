use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::ClientId;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;

use super::code_of;
use crate::persistence::token_table::Checked;

#[test]
fn a_checked_row_is_an_authorization_code() {
    let row = Checked {
        id: TokenId::parse("code").unwrap(),
        expiry: UNIX_EPOCH + Duration::from_secs(5),
        user_identifier: None,
        revoked: true,
        scopes: vec![Scope::Profile],
        client: ClientId::parse("client").unwrap(),
    };

    let code = code_of(row);

    assert_eq!(code.id.as_str(), "code");
    assert!(code.revoked);
    assert_eq!(code.user_identifier, None);
    assert_eq!(code.scopes, vec![Scope::Profile]);
    assert_eq!(code.client.as_str(), "client");
}
