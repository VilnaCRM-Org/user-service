//! Finds the account that a confirmation token belongs to.
//!
//! The REST operation and the mutation read the account before they confirm it: the first answers
//! 404 for a token that confirms nobody, the second returns the account.

use std::sync::Arc;

use shared_domain::{Clock, Query, QueryHandler};
use user_domain::confirmation::{ConfirmationStore, ConfirmationToken};
use user_domain::credential::TokenHash;
use user_domain::user::{User, UserRecord, UserRepository};

use super::ConfirmUserError;
use crate::query::get_user::{AvatarUrls, UserView};

/// Finds the token and the account of a token as the mail carried it.
#[derive(Debug, Clone)]
pub struct TokenLookup {
    users: Arc<dyn UserRepository>,
    confirmations: Arc<dyn ConfirmationStore>,
    token_hash: Arc<dyn TokenHash>,
    clock: Arc<dyn Clock>,
}

impl TokenLookup {
    /// The lookup over the ports.
    #[must_use]
    pub fn new(
        users: Arc<dyn UserRepository>,
        confirmations: Arc<dyn ConfirmationStore>,
        token_hash: Arc<dyn TokenHash>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            users,
            confirmations,
            token_hash,
            clock,
        }
    }

    /// The stored token and its account.
    ///
    /// # Errors
    ///
    /// [`ConfirmUserError::TokenNotFound`] when no live token has the digest or it was issued for
    /// another address than the account has now, [`ConfirmUserError::UserNotFound`] when the
    /// account is gone, [`ConfirmUserError::Store`] when a store fails.
    pub async fn find(&self, token: &str) -> Result<(ConfirmationToken, User), ConfirmUserError> {
        let digest = self.token_hash.digest(token);
        let stored = self
            .confirmations
            .find_by_hash(&digest)
            .await?
            .ok_or(ConfirmUserError::TokenNotFound)?;
        let user = self
            .users
            .find_by_id(&stored.user_id.to_string())
            .await?
            .ok_or(ConfirmUserError::UserNotFound)?;
        if stored.confirms(user.email(), self.clock.now()) {
            Ok((stored, user))
        } else {
            Err(ConfirmUserError::TokenNotFound)
        }
    }
}

/// Reads the account that `token` belongs to.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmationTarget {
    /// The token as the mail carried it.
    pub token: String,
}

impl std::fmt::Debug for ConfirmationTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmationTarget").finish_non_exhaustive()
    }
}

/// What a [`ConfirmationTarget`] found: the account as the REST and GraphQL adapters answer it, and
/// what [`ConfirmUser`](super::ConfirmUser) needs so that the confirmation does not read it again.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmationFound {
    /// The account as it is before the confirmation.
    pub view: UserView,
    /// The digest of the token that was found.
    pub token_hash: String,
    /// The stored state of the account.
    pub user: UserRecord,
}

impl std::fmt::Debug for ConfirmationFound {
    /// The digest of the token and the address of the account stay out of logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmationFound")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl Query for ConfirmationTarget {
    type Output = ConfirmationFound;
    type Error = ConfirmUserError;
    const NAME: &'static str = "ConfirmationTarget";
}

/// Handles [`ConfirmationTarget`].
#[derive(Debug, Clone)]
pub struct ConfirmationTargetHandler {
    lookup: TokenLookup,
    avatars: AvatarUrls,
}

impl ConfirmationTargetHandler {
    /// The handler over `lookup`; `avatars` builds the avatar URL of the account.
    #[must_use]
    pub const fn new(lookup: TokenLookup, avatars: AvatarUrls) -> Self {
        Self { lookup, avatars }
    }
}

#[async_trait::async_trait]
impl QueryHandler<ConfirmationTarget> for ConfirmationTargetHandler {
    async fn handle(
        &self,
        query: ConfirmationTarget,
    ) -> Result<ConfirmationFound, ConfirmUserError> {
        let (token, user) = self.lookup.find(&query.token).await?;
        Ok(ConfirmationFound {
            view: UserView::of(&user, None, &self.avatars),
            token_hash: token.token_hash,
            user: user.record().clone(),
        })
    }
}

#[cfg(test)]
mod tests;
