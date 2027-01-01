//! Registers a user (`RegisterUserCommandHandler` and the confirmation mail of
//! `UserRegisteredEventSubscriber`).
//!
//! The account, its confirmation token, its `UserRegistered` event and the intent of its
//! confirmation mail are stored in one transaction, so a registration that is visible has its mail
//! queued and a failed one leaves nothing behind. The token is 32 random bytes; the mail carries it
//! and the database keeps only its SHA-256 digest.

pub mod error;
pub mod mail;

use std::sync::Arc;

use serde_json::json;
use shared_application::outbox::user_event_message;
use shared_domain::UuidGenerator;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, Clock, Command, CommandHandler, Counter, Locale, Metrics, Uuid,
};
use user_domain::confirmation::{ConfirmationToken, Registration, RegistrationStore, TOKEN_BYTES};
use user_domain::credential::{PasswordHasher, TokenGenerator, TokenHash};
use user_domain::user::{
    EventContext, Initials, Password, PrivacyConsent, User, UserRepository, normalize_email,
};

pub use error::CreateUserError;

use crate::query::get_user::UserView;

/// Registers a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateUser {
    /// The identifier of the new user.
    pub id: Uuid,
    /// The address, trimmed and in lower case.
    pub email: String,
    /// The initials, which satisfy the policy.
    pub initials: Initials,
    /// The password, which satisfies the policy.
    pub password: Password,
    /// The version of the privacy text that the visitor accepted, as the client sent it.
    pub accepted_privacy_version: Option<String>,
    /// The language of the request, which the confirmation mail and its link are in.
    pub locale: Locale,
}

impl CreateUser {
    /// The command for `email`, which is trimmed and lower-cased as the PHP command handler did; its
    /// mail is in English until [`CreateUser::with_locale`] names another language.
    #[must_use]
    pub fn new(id: Uuid, email: &str, initials: Initials, password: Password) -> Self {
        Self {
            id,
            email: normalize_email(email),
            initials,
            password,
            accepted_privacy_version: None,
            locale: Locale::default(),
        }
    }

    /// The same command of a request in the language `locale`.
    #[must_use]
    pub const fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = locale;
        self
    }

    /// The same command of a visitor who accepted the `version` of the privacy text.
    #[must_use]
    pub fn with_accepted_privacy_version(mut self, version: Option<String>) -> Self {
        self.accepted_privacy_version = version;
        self
    }

    /// The account as the client reads it right after the registration: unconfirmed, with a
    /// password, without an avatar.
    #[must_use]
    pub fn view(&self) -> UserView {
        UserView {
            id: self.id.to_string(),
            email: self.email.clone(),
            initials: self.initials.as_str().to_owned(),
            confirmed: false,
            has_password: true,
            pending_email: None,
            two_factor_enabled: None,
            avatar_url: None,
        }
    }
}

impl Command for CreateUser {
    type Error = CreateUserError;
    const NAME: &'static str = "CreateUser";
}

/// What the handler needs from the outside.
#[derive(Debug, Clone)]
pub struct CreateUserPorts {
    /// The users, to see that the address is free.
    pub users: Arc<dyn UserRepository>,
    /// Stores the registration.
    pub registrations: Arc<dyn RegistrationStore>,
    /// Hashes the password.
    pub hasher: Arc<dyn PasswordHasher>,
    /// Generates the confirmation token.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Digests the confirmation token.
    pub token_hash: Arc<dyn TokenHash>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// Where `user_service_users_registered_total` is counted.
    pub metrics: Arc<dyn Metrics>,
}

/// Settings of the handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateUserSettings {
    /// The origin the links of the mail are built on.
    pub frontend_base_url: String,
    /// The topic of the events of the users.
    pub events_topic: String,
    /// The versions of the privacy text that a visitor may accept.
    pub privacy_versions: Vec<String>,
}

/// Handles [`CreateUser`].
#[derive(Debug, Clone)]
pub struct CreateUserHandler {
    ports: CreateUserPorts,
    settings: CreateUserSettings,
}

impl CreateUserHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: CreateUserPorts, settings: CreateUserSettings) -> Self {
        Self { ports, settings }
    }

    /// The ports of the handler, for the batch registration that builds on it.
    pub(crate) const fn ports(&self) -> &CreateUserPorts {
        &self.ports
    }

    async fn register(&self, command: CreateUser) -> Result<(), CreateUserError> {
        self.ensure_known_version(&command)?;
        self.ensure_free(&command.email).await?;
        let registration = self.prepare(command).await?;
        self.ports.registrations.register(&registration).await?;
        self.ports.metrics.increment(Counter::UsersRegistered, &[]);
        Ok(())
    }

    /// Hashes the password and puts the account, its confirmation token, its events and the intent
    /// of its mail together, without storing anything.
    pub(crate) async fn prepare(
        &self,
        command: CreateUser,
    ) -> Result<Registration, CreateUserError> {
        let hash = self
            .ports
            .hasher
            .hash(command.password.expose())
            .await
            .map_err(CreateUserError::Hashing)?;
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        let mut user = User::register(command.id, &command.email, &command.initials, hash, context);
        let outbox = self.outbox(&mut user)?;
        let secret = self.ports.tokens.generate(TOKEN_BYTES);
        let digest = self.ports.token_hash.digest(&secret);
        let link =
            mail::confirmation_link(&self.settings.frontend_base_url, &secret, command.locale);
        Ok(Registration {
            token: ConfirmationToken::issue(digest.clone(), command.id, command.email.clone(), now),
            mails: vec![mail::confirmation_intent(
                context.event_id,
                &command.email,
                link,
                digest,
            )],
            outbox,
            user,
            consent: command
                .accepted_privacy_version
                .map(|version| PrivacyConsent {
                    version,
                    accepted_at: now,
                }),
        })
    }

    /// Refuses a version of the privacy text that the service does not know; a command without one
    /// passes, as the clients that do not ask for the consent yet send none.
    fn ensure_known_version(&self, command: &CreateUser) -> Result<(), CreateUserError> {
        match &command.accepted_privacy_version {
            Some(version) if !self.settings.privacy_versions.contains(version) => {
                Err(CreateUserError::UnknownPrivacyVersion)
            }
            _ => Ok(()),
        }
    }

    async fn ensure_free(&self, email: &str) -> Result<(), CreateUserError> {
        let owners = self
            .ports
            .users
            .find_by_email_case_insensitive(email)
            .await?;
        if owners.is_empty() {
            Ok(())
        } else {
            Err(CreateUserError::DuplicateEmail {
                email: email.to_owned(),
            })
        }
    }

    /// The envelopes of the events of `user`: the id of the user and the event name, never the
    /// address.
    fn outbox(&self, user: &mut User) -> Result<Vec<OutboxMessage>, CreateUserError> {
        user.pull_domain_events()
            .iter()
            .map(|event| {
                let data = json!({ "userId": event.aggregate_id().to_string() });
                user_event_message(&self.settings.events_topic, event.as_ref(), &data)
                    .map_err(CreateUserError::Event)
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl CommandHandler<CreateUser> for CreateUserHandler {
    async fn handle(&self, command: CreateUser) -> Result<(), CreateUserError> {
        self.register(command).await
    }
}

#[cfg(test)]
mod tests;
