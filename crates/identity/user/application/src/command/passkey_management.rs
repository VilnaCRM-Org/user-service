//! Lists and removes the passkeys of a signed-in user.
//!
//! The PHP service has no such operation: a passkey could be added and never taken away. `list`
//! answers the passkeys of the caller, without the public key and the counter. `remove` is a step-up
//! of the same kind as the unlink of a provider (`social_unlink`): the order is a recent sign-in,
//! the guards, then the second factor, so a refused removal never spends a code.
//!
//! - A passkey that the caller does not have, another user's included, is not found.
//! - The last way to sign in cannot be removed: a known password, another passkey or a linked
//!   provider is another way, and an account whose password state is unknown counts as having none,
//!   so that it can never lock itself out. Two removals of the two passkeys of such an account may
//!   both pass the check; the guard is therefore enforced again after the removal, and the passkey
//!   is put back when nothing remains.
//! - Once the passkey is gone the handler writes the audit line `auth.passkey.removed` and appends
//!   the event `user.passkey_removed`, which the account notifications turn into a record for the
//!   owner (see `deviations.md`, SEC-06). A failure of the outbox is reported to the caller, who is
//!   told that the removal failed, though the passkey is gone.

pub mod error;
pub mod event;

use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::passkey::{
    GuardedSave, PasskeyCredential, PasskeyCredentialStore, PasskeyEventSink, PasskeyEventsFailed,
};
use user_domain::social::SocialIdentityRepository;
use user_domain::user::{User, UserRepository};

use crate::audit;
use crate::query::get_user::access::user_role;
use crate::step_up::StepUp;
pub use error::{PasskeyManagementError, PasskeyManagementFailure};
use event::PasskeyRemoved;

/// What a signed-in user may see of one of the passkeys: never the public key or the counter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeySummary {
    /// The identifier of the passkey, which `remove` takes.
    pub id: String,
    /// The name of the passkey.
    pub label: String,
    /// When it was registered.
    pub created_at: SystemTime,
    /// When it last signed in; `None` for a passkey that never did.
    pub last_used_at: Option<SystemTime>,
}

impl From<PasskeyCredential> for PasskeySummary {
    fn from(credential: PasskeyCredential) -> Self {
        Self {
            id: credential.id,
            label: credential.label,
            created_at: credential.created_at,
            last_used_at: credential.last_used_at,
        }
    }
}

/// What a signed-in user sends to remove a passkey.
#[derive(Clone, PartialEq, Eq)]
pub struct RemovePasskey {
    /// The identifier of the passkey, as the client wrote it.
    pub id: String,
    /// The second-factor code, when the client sent it.
    pub two_factor_code: Option<String>,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for RemovePasskey {
    /// Prints the passkey and leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RemovePasskey")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// What the use cases read and write.
#[derive(Debug, Clone)]
pub struct PasskeyManagementPorts {
    /// The users, to find the account of the token.
    pub users: Arc<dyn UserRepository>,
    /// The credentials of the users.
    pub credentials: Arc<dyn PasskeyCredentialStore>,
    /// The linked providers, which are a way to sign in besides the password and the passkeys.
    pub identities: Arc<dyn SocialIdentityRepository>,
    /// The step-up checks of the removal.
    pub step_up: StepUp,
    /// Where the event of a removal goes.
    pub events: Arc<dyn PasskeyEventSink>,
    /// The topic of the events.
    pub events_topic: String,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Lists and removes the passkeys of signed-in users.
#[derive(Debug, Clone)]
pub struct PasskeyManagementHandler {
    ports: PasskeyManagementPorts,
}

impl PasskeyManagementHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: PasskeyManagementPorts) -> Self {
        Self { ports }
    }

    /// The passkeys of `caller`, the oldest first.
    ///
    /// # Errors
    ///
    /// [`PasskeyManagementError::Forbidden`] for a caller without `ROLE_USER` and
    /// [`PasskeyManagementError::Failed`] when the store fails.
    pub async fn list(
        &self,
        caller: Option<&Principal>,
    ) -> Result<Vec<PasskeySummary>, PasskeyManagementError> {
        let principal = user_role(caller).ok_or(PasskeyManagementError::Forbidden)?;
        let credentials = self
            .ports
            .credentials
            .find_by_user_id(principal.subject())
            .await?;
        Ok(credentials.into_iter().map(PasskeySummary::from).collect())
    }

    /// Removes the passkey of `caller` that `request` names.
    ///
    /// # Errors
    ///
    /// [`PasskeyManagementError::Forbidden`] for a caller without `ROLE_USER`,
    /// [`PasskeyManagementError::Unauthenticated`] when the token names no account, the step-up
    /// refusals, [`PasskeyManagementError::NotFound`] for a passkey that the caller does not have,
    /// [`PasskeyManagementError::LastSignInMethod`] when it is the last way to sign in and
    /// [`PasskeyManagementError::Failed`] when a store fails. Nothing is removed for any of them,
    /// and a refusal before the second factor spends no code.
    pub async fn remove(
        &self,
        caller: Option<&Principal>,
        request: &RemovePasskey,
    ) -> Result<(), PasskeyManagementError> {
        self.delete(caller, request).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                caller.map(Principal::subject),
                caller.and_then(Principal::session_id),
                &request.client_address,
                error.refusal(),
            );
        })
    }

    async fn delete(
        &self,
        caller: Option<&Principal>,
        request: &RemovePasskey,
    ) -> Result<(), PasskeyManagementError> {
        let principal = user_role(caller).ok_or(PasskeyManagementError::Forbidden)?;
        let user = self
            .ports
            .users
            .find_by_id(principal.subject())
            .await?
            .ok_or(PasskeyManagementError::Unauthenticated)?;
        self.ports.step_up.assert_recent_sign_in(principal).await?;
        let passkey = self.owned(&user, &request.id).await?;
        self.ports
            .step_up
            .assert_second_factor(&user, request.two_factor_code.as_deref())
            .await?;
        if !self.ports.credentials.delete(&passkey.id).await? {
            return Err(PasskeyManagementError::NotFound);
        }
        self.assert_a_way_remains(&user, &passkey).await?;
        self.announce(&user, &request.client_address).await
    }

    /// The passkey `id` of `user`, when removing it leaves a way to sign in.
    async fn owned(
        &self,
        user: &User,
        id: &str,
    ) -> Result<PasskeyCredential, PasskeyManagementError> {
        let passkey = self
            .ports
            .credentials
            .find_by_user_id(&user.id().to_string())
            .await?
            .into_iter()
            .find(|credential| credential.id == id)
            .ok_or(PasskeyManagementError::NotFound)?;
        if user.is_password_known() || self.ways_to_sign_in(user).await? > 1 {
            Ok(passkey)
        } else {
            Err(PasskeyManagementError::LastSignInMethod)
        }
    }

    /// How many passkeys and linked providers the account has.
    async fn ways_to_sign_in(&self, user: &User) -> Result<usize, PasskeyManagementError> {
        let user_id = user.id().to_string();
        let passkeys = self.ports.credentials.find_by_user_id(&user_id).await?;
        let identities = self.ports.identities.find_by_user(&user_id).await?;
        Ok(passkeys.len().saturating_add(identities.len()))
    }

    /// Puts the passkey back when the account would be left without a way to sign in.
    async fn assert_a_way_remains(
        &self,
        user: &User,
        removed: &PasskeyCredential,
    ) -> Result<(), PasskeyManagementError> {
        if user.is_password_known() || self.ways_to_sign_in(user).await? > 0 {
            return Ok(());
        }
        match self
            .ports
            .credentials
            .save_if_password(removed, user.password_hash())
            .await?
        {
            // A reset removes every passkey and gives the account a password: the removal stands.
            GuardedSave::PasswordChanged => Ok(()),
            GuardedSave::Stored | GuardedSave::Taken => {
                Err(PasskeyManagementError::LastSignInMethod)
            }
        }
    }

    /// Audits the removal and appends its event.
    async fn announce(
        &self,
        user: &User,
        client_address: &str,
    ) -> Result<(), PasskeyManagementError> {
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::PasskeyRemoved, AuditSubject::User(user.id())),
            client_address,
        ));
        let event = PasskeyRemoved {
            event_id: self.ports.ids.generate(),
            occurred_at: self.ports.clock.now(),
            user_id: user.id(),
        };
        let message = event
            .message(&self.ports.events_topic)
            .map_err(|_error| PasskeyEventsFailed)?;
        Ok(self.ports.events.append(message).await?)
    }
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
