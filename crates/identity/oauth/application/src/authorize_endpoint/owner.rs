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

/// The directory of the accounts could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the resource owners could not be looked up")]
pub struct OwnerDirectoryUnavailable;

/// The accounts of the resource owners, which a refresh token must still match: the user context
/// answers, so that this context never names its storage.
#[async_trait::async_trait]
pub trait OwnerDirectory: std::fmt::Debug + Send + Sync {
    /// Whether an account with exactly the address `identifier` still exists.
    ///
    /// # Errors
    ///
    /// Returns [`OwnerDirectoryUnavailable`] when the store of the accounts fails.
    async fn has_account(&self, identifier: &str) -> Result<bool, OwnerDirectoryUnavailable>;

    /// Like [`OwnerDirectory::has_account`], but waits for a removal of the account that has not
    /// committed yet and answers `false` once it has. Asked after tokens were stored, it leaves
    /// no removal that revoked before they existed unnoticed.
    ///
    /// # Errors
    ///
    /// Returns [`OwnerDirectoryUnavailable`] when the store of the accounts fails.
    async fn has_settled_account(
        &self,
        identifier: &str,
    ) -> Result<bool, OwnerDirectoryUnavailable>;
}

#[cfg(test)]
mod tests;
