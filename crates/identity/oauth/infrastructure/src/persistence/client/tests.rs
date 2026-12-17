use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;

use super::{Stored, criterion};

const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn stored() -> Stored {
    Stored {
        identifier: "client".to_owned(),
        name: "Name".to_owned(),
        secret: Some(DIGEST.to_owned()),
        redirect_uris: Some(r#"["https://example.com"]"#.to_owned()),
        grants: Some(r#"["authorization_code","password"]"#.to_owned()),
        scopes: Some(r#"["email","profile"]"#.to_owned()),
        active: false,
        allow_plain_text_pkce: true,
    }
}

#[test]
fn a_row_becomes_a_client() {
    let client = stored().check().unwrap();

    assert_eq!(client.id.as_str(), "client");
    assert_eq!(client.name, "Name");
    assert_eq!(client.secret.unwrap().as_str(), DIGEST);
    assert_eq!(client.redirect_uris.len(), 1);
    assert!(!client.active);
    assert!(client.allow_plain_text_pkce);
}

#[test]
fn the_removed_password_grant_is_dropped_from_a_stored_client() {
    let client = stored().check().unwrap();

    assert_eq!(client.grants, vec![Grant::AuthorizationCode]);
    assert!(!client.supports_grant(Grant::ClientCredentials));
    assert_eq!(client.scopes, vec![Scope::Email, Scope::Profile]);
}

#[test]
fn a_public_client_without_lists_has_empty_ones() {
    let client = Stored {
        secret: None,
        redirect_uris: None,
        grants: None,
        scopes: None,
        ..stored()
    }
    .check()
    .unwrap();

    assert!(!client.is_confidential());
    assert_eq!(client.redirect_uris, Vec::new());
    assert_eq!(client.grants, Vec::new());
    assert_eq!(client.scopes, Vec::new());
}

#[test]
fn a_row_the_model_refuses_is_an_error() {
    let clear_text_secret = Stored {
        secret: Some("ClientCredSecret".to_owned()),
        ..stored()
    };
    let bad_identifier = Stored {
        identifier: String::new(),
        ..stored()
    };
    let bad_list = Stored {
        grants: Some("{".to_owned()),
        ..stored()
    };

    assert!(clear_text_secret.check().is_err());
    assert!(bad_identifier.check().is_err());
    assert!(bad_list.check().is_err());
}

#[test]
fn an_empty_list_is_no_criterion() {
    assert_eq!(criterion("[]".to_owned(), true), None);
    assert_eq!(
        criterion(r#"["email"]"#.to_owned(), false),
        Some(r#"["email"]"#.to_owned())
    );
}
