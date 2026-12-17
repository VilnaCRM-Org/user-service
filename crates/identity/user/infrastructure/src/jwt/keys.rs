//! The PEM keys of the tokens.

use jsonwebtoken::{DecodingKey, EncodingKey};

/// A PEM key could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    /// The private key is not an unencrypted RSA key in PEM form.
    #[error("the JWT private key is not a PEM RSA private key")]
    Private,
    /// The public key is not an RSA key in PEM form.
    #[error("the JWT public key is not a PEM RSA public key")]
    Public,
}

/// The signing key of `pem`.
pub(super) fn encoding(pem: &[u8]) -> Result<EncodingKey, KeyError> {
    EncodingKey::from_rsa_pem(pem).ok().ok_or(KeyError::Private)
}

/// The verification key of `pem`.
pub(super) fn decoding(pem: &[u8]) -> Result<DecodingKey, KeyError> {
    DecodingKey::from_rsa_pem(pem).ok().ok_or(KeyError::Public)
}

#[cfg(test)]
mod tests;
