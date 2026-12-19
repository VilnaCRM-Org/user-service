//! The user aggregate with its value objects and domain events.
//!
//! Every method that changes the account records the PHP events of the same operation; the caller
//! pulls them with [`AggregateRoot::pull_domain_events`] when the change is stored. The identity and
//! the time of the events come from the command through an [`EventContext`], so that the aggregate
//! never reads a clock or generates an identifier.

pub mod avatar_key;
pub mod error;
pub mod event;
pub mod initials;
pub mod password;
pub mod repository;

use shared_domain::{AggregateRoot, RecordedEvents, Uuid};

pub use avatar_key::{AvatarKey, InvalidAvatarKey};
pub use error::PasswordAlreadySet;
pub use event::{
    AllSessionsRevoked, EmailChangeRequested, EmailChanged, EventContext, PasswordChanged,
    TwoFactorDisabled, TwoFactorEnabled, UserConfirmed, UserDeleted, UserRegistered, UserUpdated,
};
pub use initials::{Initials, InitialsError, InitialsViolation};
pub use password::{Password, PasswordPolicyError, PasswordViolation};
pub use repository::{SavedUser, UserRepository, UserRepositoryError};

/// The stored state of a user, as the repository reads it.
#[derive(Clone, PartialEq, Eq)]
pub struct UserRecord {
    /// Identifier of the user.
    pub id: Uuid,
    /// The e-mail address as the owner wrote it.
    pub email: String,
    /// The initials as stored.
    pub initials: String,
    /// The password hash as stored.
    pub password_hash: String,
    /// Whether the e-mail address is confirmed.
    pub confirmed: bool,
    /// Whether two-factor authentication is on.
    pub two_factor_enabled: bool,
    /// The encrypted two-factor secret.
    pub two_factor_secret: Option<String>,
    /// The last accepted TOTP time step.
    pub last_accepted_totp_timestep: Option<i64>,
    /// Whether the owner knows the password; `None` is unknown and reads as true.
    pub has_password: Option<bool>,
    /// The e-mail address that awaits confirmation.
    pub pending_email: Option<String>,
    /// The key of the avatar.
    pub avatar_key: Option<AvatarKey>,
}

impl std::fmt::Debug for UserRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserRecord")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The user aggregate.
pub struct User {
    state: UserRecord,
    normalized_email: String,
    events: RecordedEvents,
}

impl std::fmt::Debug for User {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("User")
            .field("id", &self.state.id)
            .finish_non_exhaustive()
    }
}

impl AggregateRoot for User {
    fn recorded_events(&mut self) -> &mut RecordedEvents {
        &mut self.events
    }
}

impl User {
    /// Registers a new, unconfirmed user whose password the owner knows, and records
    /// [`UserRegistered`].
    #[must_use]
    pub fn register(
        id: Uuid,
        email: &str,
        initials: &Initials,
        password_hash: String,
        context: EventContext,
    ) -> Self {
        let mut user = Self::restore(UserRecord {
            id,
            email: email.to_owned(),
            initials: initials.as_str().to_owned(),
            password_hash,
            confirmed: false,
            two_factor_enabled: false,
            two_factor_secret: None,
            last_accepted_totp_timestep: None,
            has_password: Some(true),
            pending_email: None,
            avatar_key: None,
        });
        user.events.record(UserRegistered {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: id,
            email: email.to_owned(),
        });
        user
    }

    /// Rebuilds a user from its stored state, without recording an event.
    #[must_use]
    pub fn restore(record: UserRecord) -> Self {
        Self {
            normalized_email: normalize_email(&record.email),
            state: record,
            events: RecordedEvents::default(),
        }
    }

    /// The stored state, for the repository.
    #[must_use]
    pub const fn record(&self) -> &UserRecord {
        &self.state
    }

    /// The identifier.
    #[must_use]
    pub const fn id(&self) -> Uuid {
        self.state.id
    }

    /// The e-mail address as the owner wrote it.
    #[must_use]
    pub fn email(&self) -> &str {
        &self.state.email
    }

    /// The lower-case, trimmed address used for the uniqueness lookup.
    #[must_use]
    pub fn normalized_email(&self) -> &str {
        &self.normalized_email
    }

    /// The initials.
    #[must_use]
    pub fn initials(&self) -> &str {
        &self.state.initials
    }

    /// The password hash.
    #[must_use]
    pub fn password_hash(&self) -> &str {
        &self.state.password_hash
    }

    /// Whether the e-mail address is confirmed.
    #[must_use]
    pub const fn is_confirmed(&self) -> bool {
        self.state.confirmed
    }

    /// The e-mail address that awaits confirmation.
    #[must_use]
    pub fn pending_email(&self) -> Option<&str> {
        self.state.pending_email.as_deref()
    }

    /// The key of the avatar.
    #[must_use]
    pub const fn avatar_key(&self) -> Option<&AvatarKey> {
        self.state.avatar_key.as_ref()
    }

    /// Whether the account has a password: an unknown state reads as true.
    #[must_use]
    pub fn has_password(&self) -> bool {
        self.state.has_password.unwrap_or(true)
    }

    /// Whether the owner is known to have a password: false for an account that only signs in
    /// through a provider and also for an unknown state. A guard that must never lock an account
    /// out uses this and not [`User::has_password`].
    #[must_use]
    pub fn is_password_known(&self) -> bool {
        self.state.has_password == Some(true)
    }

    /// Whether `new_email` is another address than the current one, compared in the normalised
    /// form of both.
    #[must_use]
    pub fn is_email_change(&self, new_email: &str) -> bool {
        normalize_email(new_email) != normalize_email(&self.state.email)
    }

    /// Marks the stored password as one that its owner does not know, as for a provider account.
    pub const fn mark_password_unknown(&mut self) {
        self.state.has_password = Some(false);
    }

    /// Replaces the password hash without an event, as the hash upgrade and the reset flow do.
    pub fn set_password_hash(&mut self, password_hash: String) {
        self.state.password_hash = password_hash;
        self.state.has_password = Some(true);
    }

    /// Replaces the hash by one of the current cost; the password stays the same, so the state of
    /// `has_password` does not change.
    pub fn upgrade_password_hash(&mut self, password_hash: String) {
        self.state.password_hash = password_hash;
    }

    /// Confirms the account and records [`UserConfirmed`].
    pub fn confirm(&mut self, token_value: &str, context: EventContext) {
        self.state.confirmed = true;
        self.events.record(UserConfirmed {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
            token_value: token_value.to_owned(),
        });
    }

    /// Applies an update.
    ///
    /// A different e-mail address becomes the pending address and records
    /// [`EmailChangeRequested`]; the current address withdraws a pending request. The initials
    /// are replaced when there are new ones. A new password hash is stored and records [`PasswordChanged`].
    pub fn update(
        &mut self,
        new_email: &str,
        new_initials: Option<&Initials>,
        new_password_hash: Option<String>,
        context: EventContext,
    ) {
        self.request_email_change(new_email, context);
        if let Some(initials) = new_initials {
            initials.as_str().clone_into(&mut self.state.initials);
        }
        if let Some(hash) = new_password_hash {
            self.state.password_hash = hash;
            self.state.has_password = Some(true);
            self.record_password_changed(context);
        }
    }

    /// Records [`UserUpdated`], which the use cases add after an update of the profile.
    pub fn record_user_updated(
        &mut self,
        previous_email: Option<String>,
        full_name_changed: bool,
        context: EventContext,
    ) {
        self.events.record(UserUpdated {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
            email: self.state.email.clone(),
            previous_email,
            full_name_changed,
        });
    }

    /// Sets the first password of an account without one and records [`PasswordChanged`].
    ///
    /// # Errors
    ///
    /// Returns [`PasswordAlreadySet`] when the account has a password.
    pub fn set_initial_password(
        &mut self,
        password_hash: String,
        context: EventContext,
    ) -> Result<(), PasswordAlreadySet> {
        if self.has_password() {
            return Err(PasswordAlreadySet);
        }
        self.state.password_hash = password_hash;
        self.state.has_password = Some(true);
        self.record_password_changed(context);
        Ok(())
    }

    /// Switches the account to `new_email`, which the caller proved to own, confirms the account,
    /// clears the pending address and records [`EmailChanged`].
    pub fn complete_email_change(&mut self, new_email: &str, context: EventContext) {
        let old_email = std::mem::replace(&mut self.state.email, new_email.to_owned());
        self.normalized_email = normalize_email(new_email);
        self.state.confirmed = true;
        self.state.pending_email = None;
        self.events.record(EmailChanged {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
            new_email: new_email.to_owned(),
            old_email,
        });
    }

    /// Withdraws the pending e-mail address.
    pub fn cancel_email_change(&mut self) {
        self.state.pending_email = None;
    }

    /// Records [`UserDeleted`] for the account.
    pub fn delete(&mut self, context: EventContext) {
        self.events.record(UserDeleted {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
            email: self.state.email.clone(),
        });
    }

    /// Sets the avatar (`None` removes it) and returns the previous key.
    pub const fn set_avatar(&mut self, key: Option<AvatarKey>) -> Option<AvatarKey> {
        std::mem::replace(&mut self.state.avatar_key, key)
    }

    /// Whether two-factor authentication is on.
    #[must_use]
    pub const fn is_two_factor_enabled(&self) -> bool {
        self.state.two_factor_enabled
    }

    /// The encrypted two-factor secret.
    #[must_use]
    pub fn two_factor_secret(&self) -> Option<&str> {
        self.state.two_factor_secret.as_deref()
    }

    /// Stores the encrypted two-factor secret.
    pub fn set_two_factor_secret(&mut self, secret: Option<String>) {
        self.state.two_factor_secret = secret;
    }

    /// Turns two-factor authentication on and records `TwoFactorEnabled`.
    pub fn enable_two_factor(&mut self, context: EventContext) {
        self.state.two_factor_enabled = true;
        self.events.record(TwoFactorEnabled {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
        });
    }

    /// Turns two-factor authentication off, forgets the secret and the last accepted step, and
    /// records `TwoFactorDisabled`.
    pub fn disable_two_factor(&mut self, context: EventContext) {
        self.state.two_factor_enabled = false;
        self.state.two_factor_secret = None;
        self.state.last_accepted_totp_timestep = None;
        self.events.record(TwoFactorDisabled {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
        });
    }

    /// Whether `timestep` was accepted already or precedes the last accepted one, so that the code
    /// is a replay.
    #[must_use]
    pub fn is_totp_timestep_replay(&self, timestep: i64) -> bool {
        self.state
            .last_accepted_totp_timestep
            .is_some_and(|last| timestep <= last)
    }

    /// Records the accepted time step. The caller checks [`User::is_totp_timestep_replay`] first,
    /// so only a step that moves forward arrives here.
    pub const fn record_accepted_totp_timestep(&mut self, timestep: i64) {
        self.state.last_accepted_totp_timestep = Some(timestep);
    }

    /// The last accepted TOTP time step.
    #[must_use]
    pub const fn last_accepted_totp_timestep(&self) -> Option<i64> {
        self.state.last_accepted_totp_timestep
    }

    fn request_email_change(&mut self, new_email: &str, context: EventContext) {
        if !self.is_email_change(new_email) {
            self.state.pending_email = None;
            return;
        }
        self.state.pending_email = Some(new_email.to_owned());
        self.events.record(EmailChangeRequested {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
            old_email: self.state.email.clone(),
            new_email: new_email.to_owned(),
        });
    }

    fn record_password_changed(&mut self, context: EventContext) {
        self.events.record(PasswordChanged {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: self.state.id,
            email: self.state.email.clone(),
        });
    }
}

/// The address in the form of the uniqueness lookup: trimmed of the PHP `trim` characters and in
/// lower case. A repository searches the stored `normalized_email` with this form.
#[must_use]
pub fn normalize_email(email: &str) -> String {
    email
        .trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\u{0B}'))
        .to_lowercase()
}

#[cfg(test)]
mod tests;
