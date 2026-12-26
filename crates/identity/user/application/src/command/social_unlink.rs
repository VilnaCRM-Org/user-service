//! Unlinking a provider account from the signed-in user (`UnlinkSocialIdentityCommandHandler`,
//! `SocialIdentityUnlinker`), for the mutation `unlinkSocialIdentityUser`.
//!
//! The order is a recent sign-in, the unlink guards, then the second factor, so a refused unlink
//! never spends a code. The last way to sign in cannot be removed: a known password or a registered
//! passkey is another way, and an account whose password state is unknown counts as having none, so it can never lock
//! itself out. The link and the tombstone that stops a silent re-attach are one write, and the
//! deletion decides a race: of several parallel unlinks of one link exactly one wins and the
//! others answer "not linked". Two unlinks of two links of an account without a password may both
//! pass the count; the guard is therefore enforced again after the removal, and the link is put
//! back when nothing remains.

use shared_domain::AuditLog;
use std::sync::Arc;

use shared_domain::{Clock, Command, CommandHandler, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::passkey::{PasskeyCredentialStore, PasskeyStoreError};
use user_domain::social::{
    EventsFailed, LinkGuard, SocialIdentity, SocialIdentityError, SocialIdentityRepository,
    SocialProvider, UnlinkedSocialIdentity,
};
use user_domain::user::{User, UserRepository, UserRepositoryError};

use crate::audit;
use crate::command::social_link::events::{Change, SocialEvents};
use crate::step_up::{StepUp, StepUpError};

/// Removes the link of `provider` from the user of `caller`.
#[derive(Clone, PartialEq, Eq)]
pub struct UnlinkSocialIdentity {
    /// Who asks.
    pub caller: Principal,
    /// The provider as the client wrote it.
    pub provider: String,
    /// The second-factor code, when the client sent it.
    pub two_factor_code: Option<String>,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for UnlinkSocialIdentity {
    /// Prints the provider and leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UnlinkSocialIdentity")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

impl Command for UnlinkSocialIdentity {
    type Error = SocialUnlinkError;
    const NAME: &'static str = "UnlinkSocialIdentity";
}

/// Why an unlink was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum SocialUnlinkError {
    /// The access token names no session.
    #[error("the access token has no session")]
    SessionMissing,
    /// The user of the token does not exist.
    #[error("user not found")]
    UserNotFound,
    /// The provider is not linked to the user.
    #[error("the provider is not linked to the user")]
    NotLinked,
    /// The link is the last way to sign in.
    #[error("the last way to sign in cannot be removed")]
    LastSignInMethod,
    /// The step-up check refused the unlink.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The store of the links failed.
    #[error(transparent)]
    Identity(SocialIdentityError),
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The store of the passkeys failed.
    #[error(transparent)]
    Passkeys(#[from] PasskeyStoreError),
    /// The event could not be stored.
    #[error(transparent)]
    Events(#[from] EventsFailed),
}

impl From<SocialIdentityError> for SocialUnlinkError {
    fn from(error: SocialIdentityError) -> Self {
        match error {
            SocialIdentityError::NotFound => Self::NotLinked,
            other @ (SocialIdentityError::ProviderAlreadyLinked
            | SocialIdentityError::ProviderAccountAlreadyLinked
            | SocialIdentityError::Unlinked
            | SocialIdentityError::Unavailable) => Self::Identity(other),
        }
    }
}

/// What the handler reads and writes.
#[derive(Debug, Clone)]
pub struct SocialUnlinkPorts {
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The linked provider accounts.
    pub identities: Arc<dyn SocialIdentityRepository>,
    /// The registered passkeys, which are a way to sign in besides the password.
    pub passkeys: Arc<dyn PasskeyCredentialStore>,
    /// The step-up checks.
    pub step_up: StepUp,
    /// Stores the event of an unlink.
    pub events: SocialEvents,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifiers of the records of unlinks.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Handles [`UnlinkSocialIdentity`].
#[derive(Debug, Clone)]
pub struct SocialUnlinkHandler {
    ports: SocialUnlinkPorts,
}

impl SocialUnlinkHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: SocialUnlinkPorts) -> Self {
        Self { ports }
    }

    async fn unlink(&self, command: UnlinkSocialIdentity) -> Result<(), SocialUnlinkError> {
        let caller = &command.caller;
        let session_id = caller
            .session_id()
            .ok_or(SocialUnlinkError::SessionMissing)?;
        let user = self
            .ports
            .users
            .find_by_id(caller.subject())
            .await
            .map_err(SocialUnlinkError::Users)?
            .ok_or(SocialUnlinkError::UserNotFound)?;
        self.ports.step_up.assert_recent_sign_in(caller).await?;
        let other_sign_in = self.has_other_sign_in(&user).await?;
        let identity = self
            .check_removable(caller.subject(), &command.provider, other_sign_in)
            .await?;
        self.ports
            .step_up
            .assert_second_factor(&user, command.two_factor_code.as_deref())
            .await?;
        self.remove(&identity, other_sign_in, user.password_hash())
            .await?;
        Ok(self
            .ports
            .events
            .publish(
                Change::Unlinked,
                caller.subject(),
                identity.provider,
                session_id,
            )
            .await?)
    }

    /// Checks that the provider can be removed without changing anything, so that a refused
    /// unlink never spends a second-factor or a recovery code. Returns the link.
    async fn check_removable(
        &self,
        user_id: &str,
        provider: &str,
        other_sign_in: bool,
    ) -> Result<SocialIdentity, SocialUnlinkError> {
        let identity = self.find(user_id, provider).await?;
        if !other_sign_in && self.count(user_id).await? < 2 {
            return Err(SocialUnlinkError::LastSignInMethod);
        }
        Ok(identity)
    }

    /// Whether the user can sign in without a provider: with a known password or with a registered
    /// passkey, as in the PHP handler. The passkeys are not read when the password decides.
    async fn has_other_sign_in(&self, user: &User) -> Result<bool, SocialUnlinkError> {
        if user.is_password_known() {
            return Ok(true);
        }
        let passkeys = self
            .ports
            .passkeys
            .find_by_user_id(&user.id().to_string())
            .await?;
        Ok(!passkeys.is_empty())
    }

    async fn find(&self, user_id: &str, name: &str) -> Result<SocialIdentity, SocialUnlinkError> {
        let provider = SocialProvider::from_input(name).ok_or(SocialUnlinkError::NotLinked)?;
        self.ports
            .identities
            .find_by_user_and_provider(user_id, provider)
            .await?
            .ok_or(SocialUnlinkError::NotLinked)
    }

    async fn count(&self, user_id: &str) -> Result<usize, SocialUnlinkError> {
        Ok(self.ports.identities.find_by_user(user_id).await?.len())
    }

    /// Removes the link and writes its tombstone. The link comes from the check that ran before
    /// the second factor, so it is looked up again: a concurrent unlink may have removed it
    /// meanwhile. The tombstone is always new, so the loser of a race is refused by the removal.
    async fn remove(
        &self,
        identity: &SocialIdentity,
        other_sign_in: bool,
        password_hash: &str,
    ) -> Result<(), SocialUnlinkError> {
        let current = self
            .ports
            .identities
            .find_by_user_and_provider(&identity.user_id, identity.provider)
            .await?;
        if current.is_none_or(|current| current.id != identity.id) {
            return Err(SocialUnlinkError::NotLinked);
        }
        let record = UnlinkedSocialIdentity {
            id: self.ports.ids.generate().to_string(),
            provider: identity.provider,
            provider_id: identity.provider_id.clone(),
            user_id: identity.user_id.clone(),
            unlinked_at: self.ports.clock.now(),
        };
        self.ports
            .identities
            .remove_and_record_unlink(identity, &record)
            .await?;
        if other_sign_in {
            return Ok(());
        }
        self.assert_a_way_remains(identity, &record, password_hash)
            .await
    }

    /// Puts the link back when the user would be left without a way to sign in, or when that
    /// cannot be told because the count failed. A password that changed meanwhile leaves the link
    /// removed: a reset removes every link, and the account then has a password.
    async fn assert_a_way_remains(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
        password_hash: &str,
    ) -> Result<(), SocialUnlinkError> {
        let remaining = self.count(&identity.user_id).await;
        if matches!(remaining, Ok(count) if count > 0) {
            return Ok(());
        }
        let guard = LinkGuard::Password(password_hash);
        if self
            .ports
            .identities
            .link_if_unchanged(identity, Some(record), guard)
            .await?
        {
            remaining.and(Err(SocialUnlinkError::LastSignInMethod))
        } else {
            remaining.map(|_count| ())
        }
    }
}

#[async_trait::async_trait]
impl CommandHandler<UnlinkSocialIdentity> for SocialUnlinkHandler {
    async fn handle(&self, command: UnlinkSocialIdentity) -> Result<(), SocialUnlinkError> {
        let caller = (
            Some(command.caller.subject().to_owned()),
            command.caller.session_id().map(str::to_owned),
        );
        let client_address = command.client_address.clone();
        self.unlink(command).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                caller.0.as_deref(),
                caller.1.as_deref(),
                &client_address,
                error.refusal(),
            );
        })
    }
}

impl SocialUnlinkError {
    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::SessionMissing | Self::UserNotFound => Some("unauthenticated"),
            Self::StepUp(error) => error.refusal(),
            Self::NotLinked
            | Self::LastSignInMethod
            | Self::Identity(..)
            | Self::Users(..)
            | Self::Passkeys(..)
            | Self::Events(..) => None,
        }
    }
}

#[cfg(test)]
mod tests;
