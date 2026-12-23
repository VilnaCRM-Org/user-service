//! Doubles of the ports of the sign-outs, and the handlers assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use user_domain::access_token::Principal;
use user_domain::session::sign_out::AllSessionsEvents;
use user_domain::session::{
    RevocationReason, RevokedCount, Session, SessionSignOut, SessionStoreError, SignOutError,
};

use super::super::sign_out_all::SignOutAllHandler;
use super::{SignOutHandler, SignOutPorts};
use crate::command::sign_in::doubles::{RecordedAudit, USER_ID};
use crate::command::two_factor::doubles::{FoundSession, session_aged};
use crate::session_guard::SessionGuard;

/// The session of the caller of the tests.
pub(crate) const SESSION_ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6d";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a call of the store was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Call {
    One {
        session_id: String,
        outbox: Vec<OutboxMessage>,
    },
    All {
        user_id: String,
        reason: RevocationReason,
        outbox: Vec<OutboxMessage>,
    },
}

/// A store that remembers the calls and answers what it was told to.
#[derive(Debug, Default)]
pub(crate) struct FakeSignOut {
    pub(crate) calls: Mutex<Vec<Call>>,
    /// The sessions that a sign-out of every session revokes.
    pub(crate) revoked_sessions: u64,
    /// Whether the session of a sign-out is missing: `true` makes it absent.
    pub(crate) missing: bool,
    pub(crate) failing: bool,
}

#[async_trait]
impl SessionSignOut for FakeSignOut {
    async fn sign_out(
        &self,
        session_id: &str,
        _at: SystemTime,
        outbox: &[OutboxMessage],
    ) -> Result<bool, SignOutError> {
        if self.failing {
            return Err(SignOutError::Store(SessionStoreError));
        }
        locked(&self.calls).push(Call::One {
            session_id: session_id.to_owned(),
            outbox: outbox.to_vec(),
        });
        Ok(!self.missing)
    }

    async fn sign_out_all(
        &self,
        user_id: &str,
        _at: SystemTime,
        reason: RevocationReason,
        events: AllSessionsEvents<'_>,
    ) -> Result<RevokedCount, SignOutError> {
        if self.failing {
            return Err(SignOutError::Store(SessionStoreError));
        }
        let revoked = RevokedCount {
            sessions: self.revoked_sessions,
            refresh_tokens: 0,
        };
        let outbox = events(revoked).map_err(SignOutError::Event)?;
        locked(&self.calls).push(Call::All {
            user_id: user_id.to_owned(),
            reason,
            outbox,
        });
        Ok(revoked)
    }
}

/// The open session of [`caller`].
fn live_session() -> FoundSession {
    let session = Session {
        id: SESSION_ID.to_owned(),
        user_id: USER_ID.to_owned(),
        ..session_aged(Duration::from_secs(10))
    };
    FoundSession {
        session: Some(session),
        failing: false,
    }
}

/// Everything a test looks at after a sign-out.
pub(crate) struct Rig {
    pub(crate) sign_out: SignOutHandler,
    pub(crate) sign_out_all: SignOutAllHandler,
    pub(crate) store: Arc<FakeSignOut>,
    pub(crate) audit: Arc<RecordedAudit>,
}

impl Rig {
    /// A rig over `store`; the clock is at the epoch plus 1,000 s and the ids count from 1.
    pub(crate) fn over(store: FakeSignOut) -> Self {
        Self::with_session(store, live_session())
    }

    /// The same rig, where the session of the caller is what `session` answers.
    pub(crate) fn with_session(store: FakeSignOut, session: FoundSession) -> Self {
        let now = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000))
            .unwrap();
        let store = Arc::new(store);
        let audit = Arc::new(RecordedAudit::default());
        let ports = SignOutPorts {
            sessions: Arc::<FakeSignOut>::clone(&store),
            clock: Arc::new(FakeClock::at(now)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            audit: Arc::<RecordedAudit>::clone(&audit),
            events_topic: "user.events.v1".to_owned(),
        };
        Self {
            sign_out: SignOutHandler::new(ports.clone()),
            sign_out_all: SignOutAllHandler::new(
                ports,
                SessionGuard::new(Arc::new(session), Arc::new(FakeClock::at(now))),
            ),
            store,
            audit,
        }
    }

    /// The calls the store got.
    pub(crate) fn calls(&self) -> Vec<Call> {
        locked(&self.store.calls).clone()
    }
}

impl Default for Rig {
    fn default() -> Self {
        Self::over(FakeSignOut::default())
    }
}

/// The caller of the tests: the user on its session.
pub(crate) fn caller() -> Principal {
    Principal::new(
        USER_ID.to_owned(),
        Some(SESSION_ID.to_owned()),
        vec!["ROLE_USER".to_owned()],
    )
}
