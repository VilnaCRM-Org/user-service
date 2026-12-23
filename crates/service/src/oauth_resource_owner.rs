//! The resource owner of the authorization endpoint: the user behind the access token of the
//! request, as the PHP `AccessTokenUserResolver` finds it.

use std::sync::Arc;

use axum::http::Extensions;
use oauth_application::authorize_endpoint::owner::{
    Account, OwnerDirectory, OwnerDirectoryUnavailable, OwnerError, ResourceOwner,
};
use oauth_application::http::authorize::ResourceOwners;
use shared_domain::Clock;
use user_domain::access_token::Principal;
use user_domain::session::SessionStore;
use user_domain::user::{AccountPresence, AccountState, UserRepository, UserRepositoryError};

const SESSION_REJECTED: &str = "Invalid access token claims.";
const USER_REJECTED: &str = "Authentication required.";

/// Resolves the owner from the [`Principal`] that the access-control layer left in the request.
#[derive(Debug)]
pub struct PrincipalResourceOwners {
    users: Arc<dyn UserRepository>,
    sessions: Arc<dyn SessionStore>,
    clock: Arc<dyn Clock>,
    accounts: Arc<dyn OwnerDirectory>,
}

impl PrincipalResourceOwners {
    /// The resolver over the users and the sessions.
    #[must_use]
    pub fn new(
        users: Arc<dyn UserRepository>,
        sessions: Arc<dyn SessionStore>,
        clock: Arc<dyn Clock>,
        accounts: Arc<dyn OwnerDirectory>,
    ) -> Self {
        Self {
            users,
            sessions,
            clock,
            accounts,
        }
    }

    async fn owner(&self, principal: &Principal) -> Result<ResourceOwner, OwnerError> {
        // The account is read before the session is checked: a change that ends the credentials
        // and commits in between either fails the check, or leaves the code with the state that it
        // ended.
        let found = self.account_of(principal.subject()).await;
        self.check_session(principal).await?;
        found
    }

    /// The owner that `subject` names, with its account as the store holds it.
    async fn account_of(&self, subject: &str) -> Result<ResourceOwner, OwnerError> {
        let found = if looks_like_uuid(subject) {
            self.users.find_by_id(subject).await
        } else {
            self.users.find_by_email(subject).await
        };
        let rejected = || OwnerError::Unauthenticated(USER_REJECTED);
        let user = found
            .map_err(|_failed| OwnerError::Unavailable)?
            .ok_or_else(rejected)?;
        let account = self
            .accounts
            .account(user.email())
            .await
            .map_err(|_failed| OwnerError::Unavailable)?
            .ok_or_else(rejected)?;
        Ok(ResourceOwner::new(user.email().to_owned()).with_account(account))
    }

    /// The session of the token must exist and be active; a token without one is rejected, as in PHP.
    async fn check_session(&self, principal: &Principal) -> Result<(), OwnerError> {
        let id = principal.session_id().unwrap_or_default();
        let now = self.clock.now();
        match self.sessions.find_session(id, now).await {
            Ok(Some(session)) if session.is_active(now) => Ok(()),
            Ok(_) => Err(OwnerError::Unauthenticated(SESSION_REJECTED)),
            Err(_failed) => Err(OwnerError::Unavailable),
        }
    }
}

#[async_trait::async_trait]
impl ResourceOwners for PrincipalResourceOwners {
    async fn resolve(&self, extensions: &Extensions) -> Result<ResourceOwner, OwnerError> {
        let Some(principal) = extensions.get::<Principal>() else {
            return Err(OwnerError::Unauthenticated(USER_REJECTED));
        };
        self.owner(principal).await
    }
}

/// The accounts that tokens and codes are checked against: the user context, asked by address.
#[derive(Debug)]
pub struct UserOwnerDirectory {
    presence: Arc<dyn AccountPresence>,
}

impl UserOwnerDirectory {
    /// The directory over the reads of the accounts.
    #[must_use]
    pub fn new(presence: Arc<dyn AccountPresence>) -> Self {
        Self { presence }
    }
}

#[async_trait::async_trait]
impl OwnerDirectory for UserOwnerDirectory {
    async fn account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        owner_account(self.presence.account(identifier).await)
    }

    async fn settled_account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        owner_account(self.presence.settled_account(identifier).await)
    }
}

/// What the user context answered, in the terms of the authorization server.
fn owner_account(
    read: Result<Option<AccountState>, UserRepositoryError>,
) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
    let found = read.map_err(|_failed| OwnerDirectoryUnavailable)?;
    Ok(found.map(|state| Account {
        id: state.id.to_string(),
        credentials_epoch: state.credentials_epoch,
    }))
}

/// Whether the subject has the shape of a UUID of version 1 to 8, as the PHP resolver tests it;
/// such a subject is looked up by id, any other by e-mail.
pub(crate) fn looks_like_uuid(subject: &str) -> bool {
    let groups: Vec<&str> = subject.split('-').collect();
    let lengths: Vec<usize> = groups.iter().map(|group| group.len()).collect();
    lengths == [8, 4, 4, 4, 12]
        && subject
            .chars()
            .all(|character| character == '-' || character.is_ascii_hexdigit())
        && groups
            .get(2)
            .and_then(|group| group.chars().next())
            .is_some_and(|version| ('1'..='8').contains(&version))
}

#[cfg(test)]
mod tests;
