//! The answer of the token endpoint.

/// The tokens a grant issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenResponse {
    /// The signed access token.
    pub access_token: String,
    /// Seconds until the access token expires.
    pub expires_in: u64,
    /// The refresh token, for the grants that issue one.
    pub refresh_token: Option<String>,
}
