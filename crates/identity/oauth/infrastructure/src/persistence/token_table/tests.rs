use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::ClientId;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use time::OffsetDateTime;

use super::{Checked, Stored};

fn stored() -> Stored {
    Stored {
        identifier: "token".to_owned(),
        expiry: OffsetDateTime::from_unix_timestamp(1_000).unwrap(),
        user_identifier: Some("user@example.com".to_owned()),
        revoked: true,
        scopes: Some(r#"["email","profile"]"#.to_owned()),
        client: "client".to_owned(),
    }
}

#[test]
fn a_row_becomes_the_types_of_the_model() {
    assert_eq!(
        stored().check().unwrap(),
        Checked {
            id: TokenId::parse("token").unwrap(),
            expiry: UNIX_EPOCH + Duration::from_secs(1_000),
            user_identifier: Some("user@example.com".to_owned()),
            revoked: true,
            scopes: vec![Scope::Email, Scope::Profile],
            client: ClientId::parse("client").unwrap(),
        }
    );
}

#[test]
fn a_row_without_scopes_has_none() {
    let row = Stored {
        scopes: None,
        user_identifier: None,
        ..stored()
    };

    let checked = row.check().unwrap();

    assert_eq!(checked.scopes, Vec::new());
    assert_eq!(checked.user_identifier, None);
}

#[test]
fn a_row_the_model_refuses_is_an_error() {
    let bad_identifier = Stored {
        identifier: String::new(),
        ..stored()
    };
    let bad_client = Stored {
        client: "a b".to_owned(),
        ..stored()
    };
    let bad_scopes = Stored {
        scopes: Some("{".to_owned()),
        ..stored()
    };

    assert!(bad_identifier.check().is_err());
    assert!(bad_client.check().is_err());
    assert!(bad_scopes.check().is_err());
}
