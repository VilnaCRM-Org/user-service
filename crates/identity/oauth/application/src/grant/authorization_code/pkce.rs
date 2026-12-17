//! PKCE (RFC 7636): the methods a code challenge may use and how a verifier is checked against
//! it (League's `S256Verifier` and `PlainVerifier`).

use oauth_domain::pkce::ChallengeDigest;

/// The longest and shortest challenge or verifier of RFC 7636 section 4.1.
const LENGTH: std::ops::RangeInclusive<usize> = 43..=128;

/// How the challenge was derived from the verifier. The methods are those League registers, in
/// the order of its list: `S256`, then `plain`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeMethod {
    /// `S256`: the challenge is the unpadded base64url of the SHA-256 of the verifier.
    S256,
    /// `plain`: the challenge is the verifier.
    Plain,
}

impl ChallengeMethod {
    /// The methods of the server, in the order the hint of an invalid method lists them.
    pub const ALL: [Self; 2] = [Self::S256, Self::Plain];

    /// The name in `code_challenge_method`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::S256 => "S256",
            Self::Plain => "plain",
        }
    }

    /// The method with the name `name`; the names are case sensitive.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.as_str() == name)
    }

    /// Whether `verifier` is the one that `challenge` was made from.
    #[must_use]
    pub fn verifies(self, digest: &dyn ChallengeDigest, verifier: &str, challenge: &str) -> bool {
        let expected = match self {
            Self::S256 => digest.s256(verifier),
            Self::Plain => verifier.to_owned(),
        };
        digest.equal(&expected, challenge)
    }
}

/// Whether `text` is a challenge or a verifier as RFC 7636 writes it: 43 to 128 characters of
/// `A-Z a-z 0-9 - . _ ~`.
#[must_use]
pub fn is_well_formed(text: &str) -> bool {
    LENGTH.contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'))
}

#[cfg(test)]
mod tests;
