//! Sign-in with a social account (`InitiateOAuthCommandHandler`, `HandleOAuthCallbackCommandHandler`,
//! `HandleOAuthCallbackDeniedCommandHandler`, `OAuthCallbackTwoFactorHandler` of the PHP service).
//!
//! The flow starts with a state, a PKCE pair and a binding token ([`SocialSignInHandler::start`]).
//! The callback consumes the state, exchanges the code, reads the profile, finds or creates the
//! user and then either opens a session or, for an account with two-factor authentication, stores
//! the pending step that the password sign-in stores too. It hands the tokens back, which a command
//! may not do; for that reason it is a use case that the REST adapter calls, not a command on the
//! bus.
//!
//! The PHP service publishes `oauth.user_created` and `oauth.user_signed_in` to a subscriber that
//! only writes a log line; the Rust service records the session in the audit channel instead, as
//! the password sign-in does, and sends no event to the bus.

pub mod resolve;

use std::sync::Arc;

use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Uuid, UuidGenerator};
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator};
use user_domain::session::{ClientContext, SessionStoreError};
use user_domain::social::{
    FlowRequest, SocialFlowError, SocialFlows, SocialIdentityError, SocialIdentityRepository,
    SocialProviders, SocialUnlinkRepository, StartedFlow,
};
use user_domain::user::{User, UserRepository, UserRepositoryError};

use crate::command::sign_in::session::SessionIssuer;
use crate::command::sign_in::{SessionPorts, SessionSettings, SignInFailure, SignedIn};

pub use resolve::Resolved;
use resolve::Resolver;

/// What the provider sent back to the callback.
#[derive(Clone, PartialEq, Eq)]
pub struct SocialCallback {
    /// The provider named by the URL.
    pub provider: String,
    /// The authorization code.
    pub code: String,
    /// The state that the flow started with.
    pub state: String,
    /// The value of the `oauth_flow_binding` cookie.
    pub flow_binding: String,
    /// The address and the user agent of the client.
    pub client: ClientContext,
}

impl std::fmt::Debug for SocialCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SocialCallback")
            .field("provider", &self.provider)
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// What the provider sent back when the user refused the consent screen.
#[derive(Clone, PartialEq, Eq)]
pub struct SocialDenial {
    /// The provider named by the URL.
    pub provider: String,
    /// The state that the flow started with.
    pub state: String,
    /// The value of the `oauth_flow_binding` cookie.
    pub flow_binding: String,
}

impl std::fmt::Debug for SocialDenial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SocialDenial")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

/// Why a social sign-in failed.
#[derive(Debug, thiserror::Error)]
pub enum SocialSignInError {
    /// The flow stopped: a refusal or a failure of the state or of the provider.
    #[error(transparent)]
    Flow(#[from] SocialFlowError),
    /// An account has the address but is not confirmed, so the provider account is not linked.
    #[error("an unconfirmed account has this e-mail address")]
    UnconfirmedAccountLink,
    /// Several local accounts have the address, so nothing is linked automatically.
    #[error("the address matches several local users")]
    DuplicateEmail,
    /// The user unlinked this provider account, so it is not attached again by itself.
    #[error("this provider account was unlinked")]
    SocialIdentityUnlinked,
    /// The link names a user that does not exist.
    #[error("the user of the linked provider account does not exist")]
    UserNotFound,
    /// The link could not be stored or read.
    #[error(transparent)]
    Identity(#[from] SocialIdentityError),
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The password hasher failed.
    #[error("the password hasher failed")]
    Hashing(#[source] HashingFailed),
    /// The session could not be opened.
    #[error("the session could not be opened")]
    Session(#[source] SignInFailure),
}

impl From<UserRepositoryError> for SocialSignInError {
    fn from(error: UserRepositoryError) -> Self {
        match error {
            UserRepositoryError::DuplicateEmail { .. } => Self::DuplicateEmail,
            other @ UserRepositoryError::Unavailable => Self::Users(other),
        }
    }
}

impl From<HashingFailed> for SocialSignInError {
    fn from(error: HashingFailed) -> Self {
        Self::Hashing(error)
    }
}

impl From<SignInFailure> for SocialSignInError {
    fn from(error: SignInFailure) -> Self {
        Self::Session(error)
    }
}

impl From<SessionStoreError> for SocialSignInError {
    fn from(error: SessionStoreError) -> Self {
        Self::Session(SignInFailure::Sessions(error))
    }
}

/// What the social sign-in reads and writes.
#[derive(Debug, Clone)]
pub struct SocialSignInPorts {
    /// Starts a flow and consumes its state.
    pub flows: Arc<dyn SocialFlows>,
    /// The providers that are switched on.
    pub providers: SocialProviders,
    /// The linked provider accounts.
    pub identities: Arc<dyn SocialIdentityRepository>,
    /// The records of unlinks.
    pub unlinks: Arc<dyn SocialUnlinkRepository>,
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Hashes the random password of a new account.
    pub hasher: Arc<dyn PasswordHasher>,
    /// The source of the random password.
    pub tokens: Arc<dyn TokenGenerator>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifiers of new accounts and links.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Signs users in with a social account.
#[derive(Debug, Clone)]
pub struct SocialSignInHandler {
    ports: SocialSignInPorts,
    sessions: SessionIssuer,
    audit: Arc<dyn AuditLog>,
}

impl SocialSignInHandler {
    /// The handler over `ports`; sessions are opened over `sessions` with the lifetimes of
    /// `settings`.
    #[must_use]
    pub fn new(
        ports: SocialSignInPorts,
        sessions: SessionPorts,
        settings: SessionSettings,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            ports,
            sessions: SessionIssuer::new(sessions, settings),
            audit,
        }
    }

    /// Starts a flow for `provider`; `redirect_uri` is recorded in the state.
    ///
    /// # Errors
    ///
    /// [`SocialFlowError::UnsupportedProvider`] for another provider,
    /// [`SocialFlowError::StateStoreUnavailable`] when the state cannot be stored.
    pub async fn start(
        &self,
        provider: &str,
        redirect_uri: &str,
    ) -> Result<StartedFlow, SocialFlowError> {
        self.ports
            .flows
            .start(&FlowRequest {
                provider: provider.to_owned(),
                redirect_uri: redirect_uri.to_owned(),
                link: None,
            })
            .await
    }

    /// Ends a flow that the user refused on the consent screen: the state is consumed, and a
    /// sign-in flow answers with the missing-parameters refusal. A refusal signs nobody in, so the
    /// answer is always the error: the refusals of the state (`invalid_state`,
    /// `provider_mismatch`) or, for a valid state, [`SocialFlowError::MissingParameters`].
    pub async fn deny(&self, denial: &SocialDenial) -> SocialSignInError {
        match self
            .ports
            .flows
            .consume(&denial.provider, &denial.state, &denial.flow_binding)
            .await
        {
            Ok(_flow) => SocialFlowError::MissingParameters.into(),
            Err(refusal) => refusal.into(),
        }
    }

    /// Completes the flow of `callback`.
    ///
    /// # Errors
    ///
    /// The refusals of the state and of the provider, [`SocialSignInError::UnconfirmedAccountLink`],
    /// [`SocialSignInError::DuplicateEmail`], [`SocialSignInError::SocialIdentityUnlinked`], and
    /// the failures of the stores. No session is opened for any of them.
    pub async fn callback(&self, callback: &SocialCallback) -> Result<SignedIn, SocialSignInError> {
        let flow = self
            .ports
            .flows
            .consume(&callback.provider, &callback.state, &callback.flow_binding)
            .await?;
        if flow.link.is_some() {
            // A link flow is completed by the linking story; it is no sign-in.
            return Err(SocialFlowError::InvalidState.into());
        }
        let client = self.ports.providers.get(&callback.provider)?;
        let token = client
            .exchange_code(&callback.code, &flow.code_verifier)
            .await?;
        let profile = client.fetch_profile(&token).await?;
        let resolved = Resolver::new(&self.ports)
            .resolve(client.provider(), &profile)
            .await?;
        self.finish(&resolved.user, &callback.client).await
    }

    async fn finish(
        &self,
        user: &User,
        client: &ClientContext,
    ) -> Result<SignedIn, SocialSignInError> {
        if user.is_two_factor_enabled() {
            let pending_session_id = self.sessions.begin_two_factor_for(user, false).await?;
            return Ok(SignedIn::TwoFactorPending { pending_session_id });
        }
        let (session_id, tokens) = self.sessions.open_for(user, client, false).await?;
        self.audit_signed_in(user, session_id, client);
        Ok(SignedIn::Tokens(tokens))
    }

    fn audit_signed_in(&self, user: &User, session_id: Uuid, client: &ClientContext) {
        let event = AuditEvent::new(AuditKind::SigninSuccess, AuditSubject::User(user.id()))
            .with_session(session_id);
        let event = match client.ip_address.parse() {
            Ok(address) => event.with_client_ip(address),
            Err(_not_an_address) => event,
        };
        self.audit.record(&event);
    }
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
