//! The currency checks of the tokens a mail may carry, one per kind of token.
//!
//! The token stories register their check (confirmation tokens, password-reset tokens, e-mail
//! change requests); a kind without a check is answered with [`CurrencyError::Unregistered`], so
//! its mails wait and are never sent on a guess.

use std::collections::BTreeMap;
use std::sync::Arc;

use shared_domain::port::mail::{CurrencyCheck, CurrencyError, TokenKind, TokenReference};

/// Dispatches a token to the check of its kind.
#[derive(Debug, Default)]
pub struct CurrencyRegistry {
    checks: BTreeMap<TokenKind, Arc<dyn CurrencyCheck>>,
}

impl CurrencyRegistry {
    /// A registry without any check.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The registry with `check` answering for `kind`.
    #[must_use]
    pub fn with(mut self, kind: TokenKind, check: Arc<dyn CurrencyCheck>) -> Self {
        self.checks.insert(kind, check);
        self
    }
}

#[async_trait::async_trait]
impl CurrencyCheck for CurrencyRegistry {
    async fn is_current(&self, token: &TokenReference) -> Result<bool, CurrencyError> {
        match self.checks.get(&token.kind) {
            Some(check) => check.is_current(token).await,
            None => Err(CurrencyError::Unregistered),
        }
    }
}

#[cfg(test)]
mod tests;
