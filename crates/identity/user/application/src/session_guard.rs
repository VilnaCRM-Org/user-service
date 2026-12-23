//! The order of a change of an account that a signed-in caller asks for.
//!
//! The session check in front of the handlers runs when the head of a request arrives, and the body
//! may arrive long after. So a handler reads the account first and then requires the session of the
//! caller to be active. A reset that committed before the read has ended the session, and one that
//! commits after it changes the password, which the write of the credentials compares.

use std::sync::Arc;

use shared_domain::Clock;
use user_domain::access_token::Principal;
use user_domain::session::{Session, SessionStore, SessionStoreError};

/// Reads the session of a caller.
#[derive(Debug, Clone)]
pub struct SessionGuard {
    sessions: Arc<dyn SessionStore>,
    clock: Arc<dyn Clock>,
}

impl SessionGuard {
    /// The guard over `sessions` at the time of `clock`.
    #[must_use]
    pub fn new(sessions: Arc<dyn SessionStore>, clock: Arc<dyn Clock>) -> Self {
        Self { sessions, clock }
    }

    /// Whether the session of the access token is there and active.
    ///
    /// # Errors
    ///
    /// The failure of the session store.
    pub async fn holds(&self, caller: &Principal) -> Result<bool, SessionStoreError> {
        let session = active_session(self.sessions.as_ref(), self.clock.as_ref(), caller).await?;
        Ok(session.is_some())
    }
}

/// The session of the access token, when it is there and active.
pub(crate) async fn active_session(
    sessions: &dyn SessionStore,
    clock: &dyn Clock,
    caller: &Principal,
) -> Result<Option<Session>, SessionStoreError> {
    let now = clock.now();
    let session = match caller.session_id() {
        Some(id) => sessions.find_session(id, now).await?,
        None => None,
    };
    Ok(session.filter(|session| session.is_active(now)))
}
