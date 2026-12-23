//! The resource owner: the signed-in user who grants the client access.

/// The user of the authorization request, named by what the access token carries: the e-mail of
/// the user (the `getUserIdentifier()` of the PHP security user).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceOwner {
    identifier: String,
    account: Option<Account>,
}

impl ResourceOwner {
    /// The owner whose identifier (e-mail) is `identifier`.
    #[must_use]
    pub const fn new(identifier: String) -> Self {
        Self {
            identifier,
            account: None,
        }
    }

    /// The same owner with the account that held the address when the request was authenticated,
    /// which the code carries so that the exchange can tell whether it still holds.
    #[must_use]
    pub fn with_account(mut self, account: Account) -> Self {
        self.account = Some(account);
        self
    }

    /// The identifier that an authorization code and the tokens issued from it carry.
    #[must_use]
    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    /// The account of the owner, when it was read.
    #[must_use]
    pub const fn account(&self) -> Option<&Account> {
        self.account.as_ref()
    }
}

/// Which account holds an address, and how often its credentials were ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// The identifier of the account.
    pub id: String,
    /// Grows with every change that ends the credentials of the account.
    pub credentials_epoch: i64,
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

/// The accounts of the resource owners, which a token and a code must still match: the user
/// context answers, so that this context never names its storage.
#[async_trait::async_trait]
pub trait OwnerDirectory: std::fmt::Debug + Send + Sync {
    /// The account with exactly the address `identifier`, as last committed. A grant asks before
    /// it validates and claims what was presented.
    ///
    /// # Errors
    ///
    /// Returns [`OwnerDirectoryUnavailable`] when the store of the accounts fails.
    async fn account(&self, identifier: &str)
    -> Result<Option<Account>, OwnerDirectoryUnavailable>;

    /// Like [`OwnerDirectory::account`], but waits for a change of the account that has not
    /// committed yet and answers what it left behind. Asked after tokens were stored, it leaves
    /// no change that revoked before they existed unnoticed.
    ///
    /// # Errors
    ///
    /// Returns [`OwnerDirectoryUnavailable`] when the store of the accounts fails.
    async fn settled_account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable>;
}

#[cfg(test)]
mod tests;
