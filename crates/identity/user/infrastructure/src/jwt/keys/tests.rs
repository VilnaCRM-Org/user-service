use super::*;
use crate::jwt::fixtures::{PRIVATE_PEM, PUBLIC_PEM};

#[test]
fn the_fixture_keys_are_read() {
    assert!(encoding(PRIVATE_PEM).is_ok());
    assert!(decoding(PUBLIC_PEM).is_ok());
}

#[test]
fn text_that_is_no_pem_is_refused_as_either_key() {
    assert!(matches!(encoding(b"not a key"), Err(KeyError::Private)));
    assert!(matches!(decoding(b"not a key"), Err(KeyError::Public)));
}

#[test]
fn a_key_error_names_the_key_it_concerns() {
    assert_eq!(
        KeyError::Private.to_string(),
        "the JWT private key is not a PEM RSA private key"
    );
    assert_eq!(
        KeyError::Public.to_string(),
        "the JWT public key is not a PEM RSA public key"
    );
}
