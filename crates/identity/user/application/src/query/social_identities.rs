//! The linked providers of the caller (`SocialIdentityCollectionProvider`,
//! `SocialIdentityItemProvider`), for the query fields `socialIdentities` and `socialIdentity`.
//!
//! The owner comes from the access token, never from an argument, so no caller reads the providers
//! of another user. The read model has the provider and two moments and never the provider account
//! id. The id of a linked provider is its name.

use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::{Query, QueryHandler};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::social::{
    SocialIdentity, SocialIdentityError, SocialIdentityRepository, SocialProvider,
};

/// A linked provider as its owner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialIdentityView {
    /// The provider, which is also the identifier of the resource.
    pub provider: SocialProvider,
    /// When the provider was linked.
    pub created_at: SystemTime,
    /// When the provider account last signed in.
    pub last_used_at: SystemTime,
}

impl From<&SocialIdentity> for SocialIdentityView {
    fn from(identity: &SocialIdentity) -> Self {
        Self {
            provider: identity.provider,
            created_at: identity.created_at,
            last_used_at: identity.last_used_at,
        }
    }
}

/// The linked providers could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SocialIdentitiesError {
    /// The caller is anonymous or lacks the role of a user.
    #[error("access denied")]
    Forbidden,
    /// The store of the links could not answer.
    #[error("the social identity store is unavailable")]
    Unavailable(#[source] SocialIdentityError),
}

/// Lists the providers linked to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSocialIdentities {
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
}

impl Query for ListSocialIdentities {
    type Output = Vec<SocialIdentityView>;
    type Error = SocialIdentitiesError;
    const NAME: &'static str = "ListSocialIdentities";
}

/// Reads one provider linked to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetSocialIdentity {
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
    /// The name of the provider, as the client wrote the identifier.
    pub name: String,
}

impl Query for GetSocialIdentity {
    type Output = Option<SocialIdentityView>;
    type Error = SocialIdentitiesError;
    const NAME: &'static str = "GetSocialIdentity";
}

/// Handles [`ListSocialIdentities`] and [`GetSocialIdentity`].
#[derive(Debug, Clone)]
pub struct SocialIdentitiesHandler {
    identities: Arc<dyn SocialIdentityRepository>,
}

impl SocialIdentitiesHandler {
    /// The handler over `identities`.
    #[must_use]
    pub fn new(identities: Arc<dyn SocialIdentityRepository>) -> Self {
        Self { identities }
    }
}

/// The caller when it is a user: the operations of the resource are granted to `ROLE_USER`.
fn user(caller: Option<&Principal>) -> Result<&Principal, SocialIdentitiesError> {
    caller
        .filter(|caller| caller.has_role(ROLE_USER))
        .ok_or(SocialIdentitiesError::Forbidden)
}

#[async_trait::async_trait]
impl QueryHandler<ListSocialIdentities> for SocialIdentitiesHandler {
    async fn handle(
        &self,
        query: ListSocialIdentities,
    ) -> Result<Vec<SocialIdentityView>, SocialIdentitiesError> {
        let caller = user(query.caller.as_ref())?;
        let identities = self
            .identities
            .find_by_user(caller.subject())
            .await
            .map_err(SocialIdentitiesError::Unavailable)?;
        Ok(identities.iter().map(SocialIdentityView::from).collect())
    }
}

#[async_trait::async_trait]
impl QueryHandler<GetSocialIdentity> for SocialIdentitiesHandler {
    async fn handle(
        &self,
        query: GetSocialIdentity,
    ) -> Result<Option<SocialIdentityView>, SocialIdentitiesError> {
        let caller = user(query.caller.as_ref())?;
        let Some(provider) = SocialProvider::from_input(&query.name) else {
            return Ok(None);
        };
        let identity = self
            .identities
            .find_by_user_and_provider(caller.subject(), provider)
            .await
            .map_err(SocialIdentitiesError::Unavailable)?;
        Ok(identity.as_ref().map(SocialIdentityView::from))
    }
}

#[cfg(test)]
mod tests;
