//! The grant types that the authorization server serves.

/// The text is not a grant type that the server serves.
///
/// The password grant (removed by #472), the implicit grant and every unknown name end here.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a supported grant type")]
pub struct UnsupportedGrant {
    /// The rejected text.
    pub value: String,
}

/// A grant type: the way a client obtains an access token.
///
/// There is no password variant: passwords authenticate only through `POST /api/signin`, which
/// enforces the account lockout and two-factor authentication, so the grant cannot be modelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grant {
    /// `authorization_code`, with PKCE.
    AuthorizationCode,
    /// `client_credentials`.
    ClientCredentials,
    /// `refresh_token`.
    RefreshToken,
}

impl Grant {
    /// Every grant, in the order of the wire names.
    pub const ALL: [Self; 3] = [
        Self::AuthorizationCode,
        Self::ClientCredentials,
        Self::RefreshToken,
    ];

    /// The name of the grant in `grant_type` and in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AuthorizationCode => "authorization_code",
            Self::ClientCredentials => "client_credentials",
            Self::RefreshToken => "refresh_token",
        }
    }

    /// The grant with the wire name `value`.
    ///
    /// # Errors
    ///
    /// Returns [`UnsupportedGrant`] for any other text, `password` included.
    pub fn parse(value: &str) -> Result<Self, UnsupportedGrant> {
        Self::ALL
            .into_iter()
            .find(|grant| grant.as_str() == value)
            .ok_or_else(|| UnsupportedGrant {
                value: value.to_owned(),
            })
    }
}

impl std::fmt::Display for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests;
