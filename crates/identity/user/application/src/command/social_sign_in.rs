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
use std::time::Duration;

use crate::audit;
use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Uuid, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator};
use user_domain::lockout::{LockoutStore, LockoutStoreError};
use user_domain::session::ClientContext;
use user_domain::social::{
    FlowRequest, SocialFlowError, SocialFlows, SocialIdentityError, SocialIdentityRepository,
    SocialProfile, SocialProviders, SocialUnlinkRepository, StartedFlow,
};
use user_domain::user::{User, UserRepository, UserRepositoryError, normalize_email};

use crate::command::sign_in::session::SessionIssuer;
use crate::command::sign_in::{SessionPorts, SessionSettings, SignInFailure, SignedIn};
use crate::command::social_link::{
    CompleteSocialLink, RESULT_CANCELLED, SocialLinkError, SocialLinkHandler, StartSocialLink,
};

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
    /// The value of the `__Host-oauth_flow_binding` cookie.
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
    /// The value of the `__Host-oauth_flow_binding` cookie.
    pub flow_binding: String,
}

impl std::fmt::Debug for SocialDenial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SocialDenial")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

/// How a callback ended.
#[derive(Debug)]
pub enum SocialOutcome {
    /// A sign-in: the session, or the pending second factor.
    SignedIn(SignedIn),
    /// A link flow of a signed-in user: the result code that the browser carries to the frontend.
    /// No session was opened.
    Link(&'static str),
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
    /// The link of a link flow failed in a way that no result code tells.
    #[error(transparent)]
    Link(#[from] SocialLinkError),
    /// The password hasher failed.
    #[error("the password hasher failed")]
    Hashing(#[source] HashingFailed),
    /// The credentials or the link changed while the sign-in ran; no session is opened.
    #[error("the account changed during the sign-in")]
    AccountChanged,
    /// The account of the address changed or is gone, so the provider account is not linked to it.
    #[error("automatic linking is blocked")]
    LinkRefused,
    /// The session could not be opened.
    #[error("the session could not be opened")]
    Session(#[source] SignInFailure),
    /// The account is locked after failed sign-ins; no session is opened.
    #[error("the account is locked")]
    Locked {
        /// How long the lock lasts.
        retry_after: Duration,
    },
    /// The lockout store could not answer, so the sign-in cannot be decided.
    #[error("the lockout store is unavailable")]
    LockoutUnavailable {
        /// How long a client should wait before it tries again.
        retry_after: Duration,
    },
}

impl From<LockoutStoreError> for SocialSignInError {
    fn from(error: LockoutStoreError) -> Self {
        Self::LockoutUnavailable {
            retry_after: error.retry_after,
        }
    }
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
        match error {
            SignInFailure::CredentialsChanged => Self::AccountChanged,
            other @ (SignInFailure::Users(_)
            | SignInFailure::Sessions(_)
            | SignInFailure::Hashing(_)
            | SignInFailure::Signing(_)) => Self::Session(other),
        }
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
    /// The lock of the account after failed sign-ins, which a social sign-in honours too.
    pub lockout: Arc<dyn LockoutStore>,
}

/// Signs users in with a social account.
#[derive(Debug, Clone)]
pub struct SocialSignInHandler {
    ports: SocialSignInPorts,
    sessions: SessionIssuer,
    audit: Arc<dyn AuditLog>,
    link: Arc<SocialLinkHandler>,
}

impl SocialSignInHandler {
    /// The handler over `ports`; sessions are opened over `sessions` with the lifetimes of
    /// `settings`, and the flows of signed-in users are completed by `link`.
    #[must_use]
    pub fn new(
        ports: SocialSignInPorts,
        sessions: SessionPorts,
        settings: SessionSettings,
        audit: Arc<dyn AuditLog>,
        link: Arc<SocialLinkHandler>,
    ) -> Self {
        Self {
            ports,
            sessions: SessionIssuer::new(sessions, settings),
            audit,
            link,
        }
    }

    /// Starts the link flow of `request` for the signed-in `caller`.
    ///
    /// # Errors
    ///
    /// See [`SocialLinkHandler::start`].
    pub async fn start_link(
        &self,
        caller: &Principal,
        request: &StartSocialLink,
    ) -> Result<StartedFlow, SocialLinkError> {
        self.link.start(caller, request).await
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

    /// Ends a flow that the user refused on the consent screen: the state is consumed first. A
    /// link flow ends as "cancelled" without touching the session or the provider and answers with
    /// that result code; a sign-in flow with a valid state answers with the missing-parameters
    /// refusal, as the state of an unknown or expired flow answers with its own refusals
    /// (`invalid_state`, `state_expired`, `provider_mismatch`).
    ///
    /// # Errors
    ///
    /// The refusals of the state and, for a sign-in flow, [`SocialFlowError::MissingParameters`].
    pub async fn deny(&self, denial: &SocialDenial) -> Result<&'static str, SocialSignInError> {
        let flow = self
            .ports
            .flows
            .consume(&denial.provider, &denial.state, &denial.flow_binding)
            .await?;
        if flow.link.is_some() {
            Ok(RESULT_CANCELLED)
        } else {
            Err(SocialFlowError::MissingParameters.into())
        }
    }

    /// Completes the flow of `callback`: a sign-in, or the link of a signed-in user, which issues
    /// no token.
    ///
    /// # Errors
    ///
    /// The refusals of the state and of the provider, [`SocialSignInError::UnconfirmedAccountLink`],
    /// [`SocialSignInError::DuplicateEmail`], [`SocialSignInError::SocialIdentityUnlinked`], and
    /// the failures of the stores. No session is opened for any of them.
    pub async fn callback(
        &self,
        callback: &SocialCallback,
    ) -> Result<SocialOutcome, SocialSignInError> {
        let flow = self
            .ports
            .flows
            .consume(&callback.provider, &callback.state, &callback.flow_binding)
            .await?;
        if let Some(link) = &flow.link {
            let request = CompleteSocialLink {
                provider: callback.provider.clone(),
                code: callback.code.clone(),
                code_verifier: flow.code_verifier.clone(),
                client_address: callback.client.ip_address.clone(),
            };
            let result = self.link.complete(link, &request).await?;
            return Ok(SocialOutcome::Link(result));
        }
        self.sign_in(callback, &flow.code_verifier).await
    }

    /// Signs in the user of the provider account of `callback`.
    async fn sign_in(
        &self,
        callback: &SocialCallback,
        code_verifier: &str,
    ) -> Result<SocialOutcome, SocialSignInError> {
        let client = self.ports.providers.get(&callback.provider)?;
        let token = client.exchange_code(&callback.code, code_verifier).await?;
        let profile = client.fetch_profile(&token).await?;
        self.assert_address_not_locked(&profile, &callback.client)
            .await?;
        let resolved = Resolver::new(&self.ports)
            .resolve(client.provider(), &profile)
            .await?;
        self.assert_not_locked(&resolved.user, &callback.client)
            .await?;
        let signed_in = self.finish(&resolved.user, &callback.client).await?;
        Ok(SocialOutcome::SignedIn(signed_in))
    }

    /// Refuses a verified address whose account is locked before the account is resolved, so a
    /// locked account gets no automatic link and no new account. The account of a provider account
    /// that is linked under another address is checked after the resolution.
    async fn assert_address_not_locked(
        &self,
        profile: &SocialProfile,
        client: &ClientContext,
    ) -> Result<(), SocialSignInError> {
        if !profile.email_verified {
            return Ok(());
        }
        let email = normalize_email(&profile.email);
        if !self
            .ports
            .lockout
            .is_locked(&email, &client.ip_address)
            .await?
        {
            return Ok(());
        }
        let mut owners = self
            .ports
            .users
            .find_by_email_case_insensitive(&email)
            .await?;
        let subject = match (owners.pop(), owners.is_empty()) {
            (Some(owner), true) => AuditSubject::User(owner.id()),
            _none_or_several => AuditSubject::Anonymous,
        };
        self.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::Lockout, subject),
            &client.ip_address,
        ));
        Err(self.locked(&email, client).await)
    }

    /// The refusal of a locked account, with the time the lock has left. The account is known to
    /// be locked, so a store that cannot say how long answers with the whole lock duration.
    async fn locked(&self, email: &str, client: &ClientContext) -> SocialSignInError {
        let lockout = &self.ports.lockout;
        let retry_after = lockout
            .lock_remaining(email, &client.ip_address)
            .await
            .unwrap_or_else(|_unavailable| lockout.policy().lock_duration);
        SocialSignInError::Locked { retry_after }
    }

    /// Refuses a locked account before a session or a pending step is opened, with the event of
    /// a locked password sign-in.
    async fn assert_not_locked(
        &self,
        user: &User,
        client: &ClientContext,
    ) -> Result<(), SocialSignInError> {
        let email = normalize_email(user.email());
        if !self
            .ports
            .lockout
            .is_locked(&email, &client.ip_address)
            .await?
        {
            return Ok(());
        }
        let event = AuditEvent::new(AuditKind::Lockout, AuditSubject::User(user.id()));
        self.audit
            .record(&audit::from_address(event, &client.ip_address));
        Err(self.locked(&email, client).await)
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
        self.audit
            .record(&audit::from_address(event, &client.ip_address));
    }
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
