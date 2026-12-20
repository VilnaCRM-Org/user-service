use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::ClientId;
use oauth_domain::token::TokenId;
use time::OffsetDateTime;

use super::Stored;

fn stored() -> Stored {
    Stored {
        identifier: "refresh".to_owned(),
        expiry: OffsetDateTime::from_unix_timestamp(7).unwrap(),
        revoked: true,
        access_token: Some("access".to_owned()),
        client: Some("alpha".to_owned()),
        user_identifier: Some("ann@example.com".to_owned()),
        authorization_code: Some("code".to_owned()),
    }
}

#[test]
fn a_row_becomes_a_refresh_token() {
    let token = stored().check().unwrap();

    assert_eq!(token.id, TokenId::parse("refresh").unwrap());
    assert_eq!(token.expiry, UNIX_EPOCH + Duration::from_secs(7));
    assert!(token.revoked);
    assert_eq!(token.access_token, Some(TokenId::parse("access").unwrap()));
    assert_eq!(token.client, Some(ClientId::parse("alpha").unwrap()));
    assert_eq!(token.user_identifier.as_deref(), Some("ann@example.com"));
}

#[test]
fn a_row_whose_access_token_was_cleared_has_none() {
    let row = Stored {
        access_token: None,
        ..stored()
    };

    assert_eq!(row.check().unwrap().access_token, None);
}

#[test]
fn a_row_the_model_refuses_is_an_error() {
    let bad_identifier = Stored {
        identifier: String::new(),
        ..stored()
    };
    let bad_access_token = Stored {
        access_token: Some("a b".to_owned()),
        ..stored()
    };
    let bad_client = Stored {
        client: Some(String::new()),
        ..stored()
    };

    let bad_code = Stored {
        authorization_code: Some("a b".to_owned()),
        ..stored()
    };

    assert!(bad_identifier.check().is_err());
    assert!(bad_access_token.check().is_err());
    assert!(bad_client.check().is_err());
    assert!(bad_code.check().is_err());
}

#[test]
fn a_row_names_the_code_it_descends_from() {
    let none = Stored {
        authorization_code: None,
        ..stored()
    };

    assert_eq!(
        stored().check().unwrap().authorization_code,
        Some(TokenId::parse("code").unwrap())
    );
    assert_eq!(none.check().unwrap().authorization_code, None);
}
