//! The account that a token of an e-mail change belongs to, read without using the token up
//! (`AbstractEmailChangeTokenMutationResolver` loads the owner of the request for the payload).

use std::sync::Arc;

use shared_domain::{Query, QueryHandler, Uuid};
use user_domain::credential::TokenHash;
use user_domain::email_change::{EmailChangeStore, RequestKind};

use crate::command::email_change::EmailChangeTokenError;

/// Asks which account the token of `kind` belongs to.
#[derive(Clone, PartialEq, Eq)]
pub struct EmailChangeOwner {
    /// Which of the two tokens it is.
    pub kind: RequestKind,
    /// The token as it was presented.
    pub token: String,
}

impl std::fmt::Debug for EmailChangeOwner {
    /// Leaves the token out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EmailChangeOwner")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl Query for EmailChangeOwner {
    type Output = Uuid;
    type Error = EmailChangeTokenError;
    const NAME: &'static str = "EmailChangeOwner";
}

/// Handles [`EmailChangeOwner`].
#[derive(Debug, Clone)]
pub struct EmailChangeOwnerHandler {
    store: Arc<dyn EmailChangeStore>,
    token_hash: Arc<dyn TokenHash>,
}

impl EmailChangeOwnerHandler {
    /// The handler over `store`; `token_hash` digests the token before the lookup.
    #[must_use]
    pub fn new(store: Arc<dyn EmailChangeStore>, token_hash: Arc<dyn TokenHash>) -> Self {
        Self { store, token_hash }
    }
}

#[async_trait::async_trait]
impl QueryHandler<EmailChangeOwner> for EmailChangeOwnerHandler {
    async fn handle(&self, query: EmailChangeOwner) -> Result<Uuid, EmailChangeTokenError> {
        self.store
            .owner(query.kind, &self.token_hash.digest(&query.token))
            .await
            .map_err(EmailChangeTokenError::Store)?
            .ok_or(EmailChangeTokenError::TokenNotFound)
    }
}

#[cfg(test)]
mod tests;
