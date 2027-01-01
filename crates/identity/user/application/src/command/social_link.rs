//! Linking a provider account to the signed-in user (`StartSocialLinkCommandHandler`,
//! `OAuthLinkCallbackHandler`, `SocialIdentityLinker::linkToUser`).
//!
//! The link starts with an authenticated call: a redirect of the browser cannot carry a bearer
//! header, so the call returns the authorization URL, and the state records the user and the
//! session. The guards run in the order of the PHP service: a recent sign-in, the cheap refusals,
//! then the second factor, so that a start that cannot succeed never spends a code. The callback
//! of the flow issues no token: it links the provider account to the user of the state, keyed by
//! the provider account id alone (an account without a verified e-mail links like any other), and
//! answers with a result code that the browser carries to the frontend.

pub mod events;

use shared_domain::AuditLog;
use std::sync::Arc;

use shared_domain::{Clock, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::session::{SessionStore, SessionStoreError};
use user_domain::social::{
    EventsFailed, FlowRequest, LinkContext, LinkGuard, SocialFlowError, SocialFlows,
    SocialIdentity, SocialIdentityError, SocialIdentityRepository, SocialProvider, SocialProviders,
    SocialUnlinkRepository, StartedFlow,
};
use user_domain::user::{User, UserRepository, UserRepositoryError};

use crate::audit;
use crate::step_up::{StepUp, StepUpError};
use events::{Change, SocialEvents};

/// The result code of a completed link.
pub const RESULT_LINKED: &str = "linked";
/// The result code of a link that the user refused on the consent screen.
pub const RESULT_CANCELLED: &str = "cancelled";
/// The result code of a link whose session ended before the callback.
const RESULT_SESSION_ENDED: &str = "link_session_ended";
/// The result code of a provider that failed.
const RESULT_PROVIDER_UNAVAILABLE: &str = "provider_unavailable";
/// The result code of a link of an account whose address is not confirmed.
const RESULT_ACCOUNT_UNCONFIRMED: &str = "account_unconfirmed";

/// Why a link was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum SocialLinkError {
    /// The access token names no session.
    #[error("the access token has no session")]
    SessionMissing,
    /// The user of the token does not exist.
    #[error("user not found")]
    UserNotFound,
    /// The session that started the link has ended, or its user is gone.
    #[error("the session that started the link has ended")]
    SessionEnded,
    /// The account is not confirmed, so no provider account is linked to it.
    #[error("the account is not confirmed")]
    AccountUnconfirmed,
    /// The step-up check refused the start.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The flow or the provider refused or failed.
    #[error(transparent)]
    Flow(#[from] SocialFlowError),
    /// The link is refused or the store failed.
    #[error(transparent)]
    Identity(#[from] SocialIdentityError),
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The session store failed.
    #[error("the session store failed")]
    Sessions(#[source] SessionStoreError),
    /// The event could not be stored.
    #[error(transparent)]
    Events(#[from] EventsFailed),
}

impl SocialLinkError {
    /// The result code that the frontend gets for a refusal that the flow ends with, `None` for a
    /// failure that is answered as an error.
    #[must_use]
    pub const fn result_code(&self) -> Option<&'static str> {
        match self {
            Self::SessionEnded => Some(RESULT_SESSION_ENDED),
            Self::AccountUnconfirmed => Some(RESULT_ACCOUNT_UNCONFIRMED),
            Self::Identity(SocialIdentityError::ProviderAlreadyLinked) => {
                Some("provider_already_linked")
            }
            Self::Identity(SocialIdentityError::ProviderAccountAlreadyLinked) => {
                Some("provider_account_already_linked")
            }
            Self::Flow(SocialFlowError::ProviderUnavailable) => Some(RESULT_PROVIDER_UNAVAILABLE),
            Self::SessionMissing
            | Self::UserNotFound
            | Self::StepUp(_)
            | Self::Flow(_)
            | Self::Identity(_)
            | Self::Users(_)
            | Self::Sessions(_)
            | Self::Events(_) => None,
        }
    }

    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::SessionMissing | Self::SessionEnded | Self::UserNotFound => {
                Some("unauthenticated")
            }
            Self::AccountUnconfirmed => Some("account_unconfirmed"),
            Self::StepUp(error) => error.refusal(),
            Self::Flow(..)
            | Self::Identity(..)
            | Self::Users(..)
            | Self::Sessions(..)
            | Self::Events(..) => None,
        }
    }
}

/// What a signed-in user sends to start the link of a provider.
#[derive(Clone, PartialEq, Eq)]
pub struct StartSocialLink {
    /// The provider named by the URL.
    pub provider: String,
    /// The address of the callback; it is recorded in the state.
    pub redirect_uri: String,
    /// The second-factor code, when the client sent it.
    pub two_factor_code: Option<String>,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for StartSocialLink {
    /// Prints the provider and leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StartSocialLink")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

/// What the callback of a provider brings to a link that a signed-in user started.
#[derive(Clone, PartialEq, Eq)]
pub struct CompleteSocialLink {
    /// The provider named by the URL.
    pub provider: String,
    /// The authorization code.
    pub code: String,
    /// The PKCE verifier of the flow that the code belongs to.
    pub code_verifier: String,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for CompleteSocialLink {
    /// Prints the provider and leaves the code and its verifier out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompleteSocialLink")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

/// What the link reads and writes.
#[derive(Debug, Clone)]
pub struct SocialLinkPorts {
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// Starts a flow.
    pub flows: Arc<dyn SocialFlows>,
    /// The providers that are switched on.
    pub providers: SocialProviders,
    /// The linked provider accounts.
    pub identities: Arc<dyn SocialIdentityRepository>,
    /// The records of unlinks.
    pub unlinks: Arc<dyn SocialUnlinkRepository>,
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The sessions: the one that started a link must be alive at its callback.
    pub sessions: Arc<dyn SessionStore>,
    /// The step-up checks of the start.
    pub step_up: StepUp,
    /// Stores the event of a link.
    pub events: SocialEvents,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifiers of new links.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Starts and completes the link of a provider account.
#[derive(Debug, Clone)]
pub struct SocialLinkHandler {
    ports: SocialLinkPorts,
}

impl SocialLinkHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: SocialLinkPorts) -> Self {
        Self { ports }
    }

    /// Starts the link of the provider of `request` for `caller`.
    ///
    /// # Errors
    ///
    /// [`SocialLinkError::SessionMissing`], [`SocialLinkError::UserNotFound`],
    /// [`SocialLinkError::AccountUnconfirmed`], the step-up refusals, [`SocialFlowError::UnsupportedProvider`] for another provider,
    /// [`SocialIdentityError::ProviderAlreadyLinked`] for a provider that is linked, and the
    /// failures of the stores. Nothing is stored for any of them, and a refusal before the second
    /// factor spends no code.
    pub async fn start(
        &self,
        caller: &Principal,
        request: &StartSocialLink,
    ) -> Result<StartedFlow, SocialLinkError> {
        self.begin(caller, request).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                Some(caller.subject()),
                caller.session_id(),
                &request.client_address,
                error.refusal(),
            );
        })
    }

    async fn begin(
        &self,
        caller: &Principal,
        request: &StartSocialLink,
    ) -> Result<StartedFlow, SocialLinkError> {
        let session_id = caller.session_id().ok_or(SocialLinkError::SessionMissing)?;
        let user = self
            .ports
            .users
            .find_by_id(caller.subject())
            .await
            .map_err(SocialLinkError::Users)?
            .ok_or(SocialLinkError::UserNotFound)?;
        if !user.is_confirmed() {
            return Err(SocialLinkError::AccountUnconfirmed);
        }
        self.ports.step_up.assert_recent_sign_in(caller).await?;
        let linked = self.ports.providers.get(&request.provider)?.provider();
        if self
            .ports
            .identities
            .find_by_user_and_provider(caller.subject(), linked)
            .await?
            .is_some()
        {
            return Err(SocialIdentityError::ProviderAlreadyLinked.into());
        }
        self.ports
            .step_up
            .assert_second_factor(&user, request.two_factor_code.as_deref())
            .await?;
        Ok(self
            .ports
            .flows
            .start(&FlowRequest {
                provider: request.provider.clone(),
                redirect_uri: request.redirect_uri.clone(),
                link: Some(LinkContext {
                    user_id: caller.subject().to_owned(),
                    session_id: session_id.to_owned(),
                }),
            })
            .await?)
    }

    /// Completes the link of the consumed state with what the provider sent back in `request`: the
    /// result code the browser carries to the frontend, [`RESULT_LINKED`] or the code of the
    /// refusal. No session is opened.
    ///
    /// # Errors
    ///
    /// The failures that the flow does not end with a result code: a store that fails and a
    /// refusal of the provider other than its unavailability.
    pub async fn complete(
        &self,
        link: &LinkContext,
        request: &CompleteSocialLink,
    ) -> Result<&'static str, SocialLinkError> {
        let linked = self.link(link, request).await;
        match linked.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                Some(&link.user_id),
                Some(&link.session_id),
                &request.client_address,
                error.refusal(),
            );
        }) {
            Ok(()) => Ok(RESULT_LINKED),
            Err(refusal) => refusal.result_code().ok_or(refusal),
        }
    }

    /// A sign-in session that ended, a user that is gone or a session of another user ends the
    /// link before the provider is called.
    async fn link(
        &self,
        link: &LinkContext,
        request: &CompleteSocialLink,
    ) -> Result<(), SocialLinkError> {
        // Read before the session is checked: a reset that commits later ends the session, which
        // is seen here, or changes the password, which is seen when the link is stored.
        let user = self
            .ports
            .users
            .find_by_id(&link.user_id)
            .await
            .map_err(SocialLinkError::Users)?;
        self.assert_session_alive(link).await?;
        let client = self.ports.providers.get(&request.provider)?;
        let token = client
            .exchange_code(&request.code, &request.code_verifier)
            .await?;
        let provider_id = client.fetch_provider_id(&token).await?;
        let user = user.ok_or(SocialLinkError::SessionEnded)?;
        self.link_to_user(&user, client.provider(), &provider_id)
            .await?;
        Ok(self
            .ports
            .events
            .publish(
                Change::Linked,
                &link.user_id,
                client.provider(),
                &link.session_id,
            )
            .await?)
    }

    /// A sign-out or a sign-out of all sessions between the start and the callback cancels the
    /// link: the browser that holds the flow cookie is no longer signed in.
    async fn assert_session_alive(&self, link: &LinkContext) -> Result<(), SocialLinkError> {
        let now = self.ports.clock.now();
        let session = self
            .ports
            .sessions
            .find_session(&link.session_id, now)
            .await
            .map_err(SocialLinkError::Sessions)?;
        match session {
            Some(session) if session.is_active(now) && session.user_id == link.user_id => Ok(()),
            _ended => Err(SocialLinkError::SessionEnded),
        }
    }

    /// Stores the link, and forgets the record of an earlier unlink of the same provider account
    /// in the same write, so a link that loses a duplicate race keeps the record.
    async fn link_to_user(
        &self,
        user: &User,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<(), SocialLinkError> {
        let user_id = &user.id().to_string();
        if !user.is_confirmed() {
            return Err(SocialLinkError::AccountUnconfirmed);
        }
        self.assert_linkable(user_id, provider, provider_id).await?;
        let tombstone = self
            .ports
            .unlinks
            .find(user_id, provider, provider_id)
            .await?;
        let identity = SocialIdentity::new(
            self.ports.ids.generate().to_string(),
            provider,
            provider_id.to_owned(),
            user_id.to_owned(),
            self.ports.clock.now(),
        );
        let stored = self
            .ports
            .identities
            .link_if_unchanged(
                &identity,
                tombstone.as_ref(),
                LinkGuard::Password(user.password_hash()),
            )
            .await?;
        if stored {
            Ok(())
        } else {
            Err(SocialLinkError::SessionEnded)
        }
    }

    async fn assert_linkable(
        &self,
        user_id: &str,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<(), SocialIdentityError> {
        if let Some(existing) = self
            .ports
            .identities
            .find_by_account(provider, provider_id)
            .await?
        {
            return Err(if existing.user_id == user_id {
                SocialIdentityError::ProviderAlreadyLinked
            } else {
                SocialIdentityError::ProviderAccountAlreadyLinked
            });
        }
        if self
            .ports
            .identities
            .find_by_user_and_provider(user_id, provider)
            .await?
            .is_some()
        {
            return Err(SocialIdentityError::ProviderAlreadyLinked);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
