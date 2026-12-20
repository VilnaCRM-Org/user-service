//! What a password reset does to the provider accounts linked to the user.
//!
//! A linked provider account is a way to sign in, so one that was linked before the reset (maybe
//! by whoever the reset was meant to lock out) must not survive it. The hook removes every link
//! in the transaction of the reset, records each one as an unlink, so that the provider account
//! is not linked again by its address, and appends the event that an unlink publishes to the
//! outbox, which tells the owner of the account.

use std::sync::Arc;

use shared_application::outbox::EnvelopeError;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{BoxError, Clock, UuidGenerator};
use shared_infrastructure::persistence::outbox;
use user_application::command::social_link::events::{Change, SocialIdentityChanged};
use user_domain::password_reset::{CredentialResetHook, ResetTransaction};
use user_domain::social::SocialProvider;
use user_domain::user::User;
use user_infrastructure::persistence::{PgResetTransaction, unlink_all};

/// The session that the events of this change name: there is none, the reset is the cause.
const CAUSE: &str = "password_reset";

/// Unlinks the provider accounts of a user whose password was reset, in the transaction of the
/// confirmation.
#[derive(Debug, Clone)]
pub struct SocialIdentitiesReset {
    topic: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
}

impl SocialIdentitiesReset {
    /// The hook that publishes its events to `topic`.
    #[must_use]
    pub fn new(topic: String, clock: Arc<dyn Clock>, ids: Arc<dyn UuidGenerator>) -> Self {
        Self { topic, clock, ids }
    }

    fn message(
        &self,
        user: &User,
        provider: SocialProvider,
    ) -> Result<OutboxMessage, EnvelopeError> {
        SocialIdentityChanged {
            change: Change::Unlinked,
            event_id: self.ids.generate(),
            occurred_at: self.clock.now(),
            user_id: user.id(),
            provider,
            session_id: CAUSE.to_owned(),
        }
        .message(&self.topic)
    }
}

#[async_trait::async_trait]
impl CredentialResetHook for SocialIdentitiesReset {
    async fn reset(
        &self,
        transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgResetTransaction::of(transaction)
            .ok_or("the password reset does not run on PostgreSQL")?;
        let ids = Arc::clone(&self.ids);
        let providers = unlink_all(
            transaction.connection(),
            &user.id().to_string(),
            self.clock.now(),
            move || ids.generate().to_string(),
        )
        .await?;
        let messages = providers
            .into_iter()
            .map(|provider| self.message(user, provider))
            .collect::<Result<Vec<_>, _>>()?;
        outbox::append(transaction.connection(), &messages).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
