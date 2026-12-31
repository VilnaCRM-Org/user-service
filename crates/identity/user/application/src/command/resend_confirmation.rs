//! Sends a new confirmation mail (`ResendEmailProcessor`, `ResendEmailMutationResolver` and
//! `SendConfirmationEmailCommandHandler`).
//!
//! Only the owner of the account may ask. The new token replaces the old one, so the link of the
//! old mail stops working, and carries the count of sends and the wait of the old one: the resend
//! is refused until the wait of the last send has passed, and the wait grows along
//! `RESEND_BACKOFF_MINUTES`. The mail is written as an intent in the transaction that stores the
//! token; the relay sends it only while its token is still the current one. It is in the language of
//! the request that asks for it, which need not be the one of the sign-up.

pub mod error;

use std::sync::Arc;

use shared_domain::port::mail::MailIntent;
use shared_domain::{Clock, Command, CommandHandler, Locale, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::confirmation::{ConfirmationStore, ConfirmationToken, Replacement, TOKEN_BYTES};
use user_domain::credential::{TokenGenerator, TokenHash};
use user_domain::user::{User, UserRepository, UserRepositoryError};

pub use error::ResendConfirmationError;

use super::create_user::mail::{confirmation_intent, confirmation_link};
use super::mail_link::MailLink;
use crate::query::get_user::access::owns;

/// The event type of the mail of a resend, the PHP `ConfirmationEmailSentEvent`.
pub const EVENT_TYPE: &str = "confirmation_email.send";

/// How often a resend is decided again after another resend took the token in between.
const ATTEMPTS: usize = 3;

/// Sends a new confirmation mail to the user `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResendConfirmation {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
    /// The language of the request, which the mail and its link are in.
    pub locale: Locale,
}

impl Command for ResendConfirmation {
    type Error = ResendConfirmationError;
    const NAME: &'static str = "ResendConfirmation";
}

/// What the handler needs from the outside.
#[derive(Debug, Clone)]
pub struct ResendConfirmationPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The confirmation tokens.
    pub confirmations: Arc<dyn ConfirmationStore>,
    /// Generates the new token.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Digests the new token.
    pub token_hash: Arc<dyn TokenHash>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the mail.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Handles [`ResendConfirmation`].
#[derive(Debug, Clone)]
pub struct ResendConfirmationHandler {
    ports: ResendConfirmationPorts,
    frontend_base_url: String,
}

impl ResendConfirmationHandler {
    /// The handler over `ports`; the link of the mail is built on `frontend_base_url`.
    #[must_use]
    pub const fn new(ports: ResendConfirmationPorts, frontend_base_url: String) -> Self {
        Self {
            ports,
            frontend_base_url,
        }
    }

    async fn resend(&self, command: ResendConfirmation) -> Result<(), ResendConfirmationError> {
        let user = self
            .ports
            .users
            .find_by_id(&command.id)
            .await?
            .ok_or(ResendConfirmationError::UserNotFound)?;
        if !owns(command.caller.as_ref(), &user) {
            return Err(ResendConfirmationError::Forbidden);
        }
        for _attempt in 0..ATTEMPTS {
            if self.replace_token(&user, command.locale).await? {
                return Ok(());
            }
        }
        Err(UserRepositoryError::Unavailable.into())
    }

    /// Decides the resend against the token the user has now and stores it; `false` when another
    /// resend replaced the token meanwhile.
    async fn replace_token(
        &self,
        user: &User,
        locale: Locale,
    ) -> Result<bool, ResendConfirmationError> {
        let previous = self.ports.confirmations.find_by_user(user.id()).await?;
        let secret = self.ports.tokens.generate(TOKEN_BYTES);
        let digest = self.ports.token_hash.digest(&secret);
        let next = ConfirmationToken::resend(
            previous.as_ref(),
            digest.clone(),
            user.id(),
            user.email().to_owned(),
            self.ports.clock.now(),
        )
        .map_err(ResendConfirmationError::TooSoon)?;
        let link = confirmation_link(&self.frontend_base_url, &secret, locale);
        let mail = self.mail(user.email(), link, digest);
        let replacement = Replacement {
            previous,
            next,
            mails: vec![mail],
        };
        Ok(self.ports.confirmations.replace(&replacement).await?)
    }

    fn mail(&self, recipient: &str, link: MailLink, digest: String) -> MailIntent {
        let mut intent = confirmation_intent(self.ports.ids.generate(), recipient, link, digest);
        EVENT_TYPE.clone_into(&mut intent.key.event_type);
        intent
    }
}

#[async_trait::async_trait]
impl CommandHandler<ResendConfirmation> for ResendConfirmationHandler {
    async fn handle(&self, command: ResendConfirmation) -> Result<(), ResendConfirmationError> {
        self.resend(command).await
    }
}

#[cfg(test)]
mod tests;
