//! RSA key pairs for the tests of access tokens. They sign nothing outside the tests.

use std::path::{Path, PathBuf};

/// The PEM private key that signs the tokens of the tests.
pub const JWT_PRIVATE_PEM: &[u8] = include_bytes!("../fixtures/jwt/private.pem");

/// The PEM public key that verifies them.
pub const JWT_PUBLIC_PEM: &[u8] = include_bytes!("../fixtures/jwt/public.pem");

/// The PEM private key of a stranger: a token it signs does not verify.
pub const OTHER_PRIVATE_PEM: &[u8] = include_bytes!("../fixtures/jwt/other-private.pem");

/// The certificate, as PEM, of an authority that signed nothing; its key was thrown away.
pub const AUTHORITY_PEM: &str = include_str!("../fixtures/tls/authority.pem");

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("jwt")
        .join(name)
}

/// The file of [`JWT_PRIVATE_PEM`], for the settings that name a key file.
#[must_use]
pub fn jwt_private_key_file() -> PathBuf {
    fixture("private.pem")
}

/// The file of [`JWT_PUBLIC_PEM`], for the settings that name a key file.
#[must_use]
pub fn jwt_public_key_file() -> PathBuf {
    fixture("public.pem")
}

#[cfg(test)]
mod tests;
