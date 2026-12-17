//! The resource owner: the signed-in user who grants the client access.

/// The user of the authorization request, named by what the access token carries: the e-mail of
/// the user (the `getUserIdentifier()` of the PHP security user).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceOwner {
    identifier: String,
}

impl ResourceOwner {
    /// The owner whose identifier (e-mail) is `identifier`.
    #[must_use]
    pub const fn new(identifier: String) -> Self {
        Self { identifier }
    }

    /// The identifier that an authorization code and the tokens issued from it carry.
    #[must_use]
    pub fn identifier(&self) -> &str {
        &self.identifier
    }
}

/// Why the signed-in user could not be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OwnerError {
    /// The caller is not (or no longer) signed in; the detail is the one of the 401 document.
    #[error("{0}")]
    Unauthenticated(&'static str),
    /// The stores of the user failed.
    #[error("the resource owner could not be resolved")]
    Unavailable,
}

#[cfg(test)]
mod tests;
