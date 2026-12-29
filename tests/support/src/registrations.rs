//! An in-memory store of registrations.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use user_domain::confirmation::{MailedWriteError, Registration, RegistrationStore};
use user_domain::user::UserRepositoryError;

/// Keeps the user of every registration it is given, or refuses them all.
#[derive(Debug, Default)]
pub struct InMemoryRegistrations {
    emails: Mutex<Vec<String>>,
    failing: bool,
}

impl InMemoryRegistrations {
    /// A store that accepts every registration.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A store whose database is down: every registration is refused as unavailable.
    #[must_use]
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    /// The addresses registered so far, in order.
    #[must_use]
    pub fn emails(&self) -> Vec<String> {
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl RegistrationStore for InMemoryRegistrations {
    async fn register(&self, registration: &Registration) -> Result<(), MailedWriteError> {
        if self.failing {
            return Err(UserRepositoryError::Unavailable.into());
        }
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(registration.token.email.clone());
        Ok(())
    }

    async fn register_all(&self, registrations: &[Registration]) -> Result<(), MailedWriteError> {
        if self.failing {
            return Err(UserRepositoryError::Unavailable.into());
        }
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(
                registrations
                    .iter()
                    .map(|registration| registration.token.email.clone()),
            );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
