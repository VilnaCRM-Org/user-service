//! The digest that PKCE (RFC 7636) needs, as a port.

use std::fmt::Debug;

/// Derives the `S256` challenge of a verifier and compares two texts in constant time.
pub trait ChallengeDigest: Debug + Send + Sync {
    /// The unpadded base64url of the SHA-256 of `verifier`.
    fn s256(&self, verifier: &str) -> String;

    /// Whether the two texts are equal; the time does not depend on where they differ.
    fn equal(&self, left: &str, right: &str) -> bool;
}
