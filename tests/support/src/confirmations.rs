//! An in-memory store of confirmation tokens.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use shared_domain::Uuid;
use user_domain::confirmation::{
    ConfirmationStore, ConfirmationToken, Consumption, MailedWriteError, Replacement,
};
use user_domain::user::UserRepositoryError;

/// What a consumption wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consumed {
    /// The account that was confirmed.
    pub user_id: Uuid,
    /// Whether the account was confirmed.
    pub confirmed: bool,
    /// The topic, the event type and the payload of every outbox message.
    pub outbox: Vec<(String, String, String)>,
}

#[derive(Debug, Default)]
struct State {
    tokens: BTreeMap<String, ConfirmationToken>,
    consumed: Vec<Consumed>,
    replacements: Vec<Replacement>,
    refuse_replace: bool,
}

/// Keeps the confirmation tokens by digest and records what was consumed and replaced, or answers
/// every call as unavailable.
#[derive(Debug, Default)]
pub struct InMemoryConfirmations {
    state: Mutex<State>,
    failing: bool,
}

impl InMemoryConfirmations {
    /// A working store without tokens.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A store whose database is down: every call is refused as unavailable.
    #[must_use]
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    /// The same store holding `token`.
    #[must_use]
    pub fn with(self, token: ConfirmationToken) -> Self {
        self.lock().tokens.insert(token.token_hash.clone(), token);
        self
    }

    /// The same store whose next replacements all lose their race: another resend came first.
    #[must_use]
    pub fn losing_replacements(self) -> Self {
        self.lock().refuse_replace = true;
        self
    }

    /// The token with the digest, as stored.
    #[must_use]
    pub fn token(&self, token_hash: &str) -> Option<ConfirmationToken> {
        self.lock().tokens.get(token_hash).cloned()
    }

    /// The token of the user, as stored.
    #[must_use]
    pub fn token_of(&self, user_id: Uuid) -> Option<ConfirmationToken> {
        self.lock()
            .tokens
            .values()
            .find(|token| token.user_id == user_id)
            .cloned()
    }

    /// What was consumed, in order.
    #[must_use]
    pub fn consumed(&self) -> Vec<Consumed> {
        self.lock().consumed.clone()
    }

    /// The replacements that were accepted, in order.
    #[must_use]
    pub fn replacements(&self) -> Vec<Replacement> {
        self.lock().replacements.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self) -> Result<(), UserRepositoryError> {
        if self.failing {
            Err(UserRepositoryError::Unavailable)
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl ConfirmationStore for InMemoryConfirmations {
    async fn find_by_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError> {
        self.check()?;
        Ok(self.token(token_hash))
    }

    async fn find_by_user(
        &self,
        user_id: Uuid,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError> {
        self.check()?;
        Ok(self.token_of(user_id))
    }

    async fn consume(&self, consumption: &Consumption) -> Result<bool, UserRepositoryError> {
        self.check()?;
        let mut state = self.lock();
        let live = state
            .tokens
            .get(&consumption.token_hash)
            .is_some_and(|token| token.confirms(consumption.user.email(), consumption.now));
        if !live {
            return Ok(false);
        }
        state.tokens.remove(&consumption.token_hash);
        state.consumed.push(Consumed {
            user_id: consumption.user.id(),
            confirmed: consumption.user.is_confirmed(),
            outbox: consumption
                .outbox
                .iter()
                .map(|message| {
                    (
                        message.topic.clone(),
                        message.event_type.clone(),
                        message.payload.clone(),
                    )
                })
                .collect(),
        });
        drop(state);
        Ok(true)
    }

    async fn replace(&self, replacement: &Replacement) -> Result<bool, MailedWriteError> {
        self.check()?;
        let mut state = self.lock();
        if state.refuse_replace {
            return Ok(false);
        }
        let current = state
            .tokens
            .values()
            .find(|token| token.user_id == replacement.next.user_id)
            .cloned();
        if current.as_ref().map(|token| &token.token_hash)
            != replacement.previous.as_ref().map(|token| &token.token_hash)
        {
            return Ok(false);
        }
        if let Some(current) = current {
            state.tokens.remove(&current.token_hash);
        }
        state.tokens.insert(
            replacement.next.token_hash.clone(),
            replacement.next.clone(),
        );
        state.replacements.push(replacement.clone());
        drop(state);
        Ok(true)
    }
}
