//! The resource owner of the authorization endpoint: the user behind the access token of the
//! request, as the PHP `AccessTokenUserResolver` finds it.

use std::sync::Arc;

use axum::http::Extensions;
use oauth_application::authorize_endpoint::owner::{
    OwnerDirectory, OwnerDirectoryUnavailable, OwnerError, ResourceOwner,
};
use oauth_application::http::authorize::ResourceOwners;
use shared_domain::Clock;
use user_domain::access_token::Principal;
use user_domain::session::SessionStore;
use user_domain::user::{AccountPresence, UserRepository};

const SESSION_REJECTED: &str = "Invalid access token claims.";
const USER_REJECTED: &str = "Authentication required.";

/// Resolves the owner from the [`Principal`] that the access-control layer left in the request.
#[derive(Debug)]
pub struct PrincipalResourceOwners {
    users: Arc<dyn UserRepository>,
    sessions: Arc<dyn SessionStore>,
    clock: Arc<dyn Clock>,
}

impl PrincipalResourceOwners {
    /// The resolver over the users and the sessions.
    #[must_use]
    pub fn new(
        users: Arc<dyn UserRepository>,
        sessions: Arc<dyn SessionStore>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            users,
            sessions,
            clock,
        }
    }

    async fn owner(&self, principal: &Principal) -> Result<ResourceOwner, OwnerError> {
        self.check_session(principal).await?;
        let subject = principal.subject();
        let found = if looks_like_uuid(subject) {
            self.users.find_by_id(subject).await
        } else {
            self.users.find_by_email(subject).await
        };
        match found {
            Ok(Some(user)) => Ok(ResourceOwner::new(user.email().to_owned())),
            Ok(None) => Err(OwnerError::Unauthenticated(USER_REJECTED)),
            Err(_failed) => Err(OwnerError::Unavailable),
        }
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

/// The accounts that a refresh token is checked against: the user context, asked by address.
#[derive(Debug)]
pub struct UserOwnerDirectory {
    users: Arc<dyn UserRepository>,
    presence: Arc<dyn AccountPresence>,
}

impl UserOwnerDirectory {
    /// The directory over the users, and over the read that waits for their removal.
    #[must_use]
    pub fn new(users: Arc<dyn UserRepository>, presence: Arc<dyn AccountPresence>) -> Self {
        Self { users, presence }
    }
}

#[async_trait::async_trait]
impl OwnerDirectory for UserOwnerDirectory {
    async fn has_account(&self, identifier: &str) -> Result<bool, OwnerDirectoryUnavailable> {
        match self.users.find_by_email(identifier).await {
            Ok(found) => Ok(found.is_some_and(|user| user.email() == identifier)),
            Err(_failed) => Err(OwnerDirectoryUnavailable),
        }
    }

    async fn has_settled_account(
        &self,
        identifier: &str,
    ) -> Result<bool, OwnerDirectoryUnavailable> {
        self.presence
            .has_settled_account(identifier)
            .await
            .map_err(|_failed| OwnerDirectoryUnavailable)
    }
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
