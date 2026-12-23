//! The step-up checks over doubles, for the tests of this module and of the use cases that need
//! them.

use std::sync::Arc;
use std::time::Duration;

use test_support::clock::FakeClock;

use super::{StepUp, StepUpPorts};
use crate::command::two_factor::doubles::{
    FixedTotp, FoundSession, MemoryStore, PrefixCipher, PrefixHasher, now, open_lockout,
    session_aged,
};
use crate::command::two_factor::{CheckerPorts, CodeChecker};
use crate::session_guard::SessionGuard;

/// The checks over a session that was opened `session_age` ago (`None`: no such session) and the
/// recovery-code `store`; `session_fails` makes the session store fail.
pub(crate) fn step_up(
    session_age: Option<Duration>,
    store: MemoryStore,
    session_fails: bool,
) -> StepUp {
    let clock = Arc::new(FakeClock::at(now()));
    StepUp::new(StepUpPorts {
        sessions: Arc::new(FoundSession {
            session: session_age.map(session_aged),
            failing: session_fails,
        }),
        checker: CodeChecker::new(CheckerPorts {
            totp: Arc::new(FixedTotp),
            cipher: Arc::new(PrefixCipher::default()),
            store: Arc::new(store),
            hasher: Arc::new(PrefixHasher::default()),
            clock: Arc::<FakeClock>::clone(&clock),
            lockout: open_lockout(),
        }),
        clock,
    })
}

/// The checks of a caller who signed in 10 s ago, over a hasher whose queue is full.
pub(crate) fn busy_hasher() -> StepUp {
    let store = MemoryStore::default();
    store.put("r1", "AAAA-0001", false);
    let clock = Arc::new(FakeClock::at(now()));
    StepUp::new(StepUpPorts {
        sessions: Arc::new(FoundSession {
            session: Some(session_aged(Duration::from_secs(10))),
            failing: false,
        }),
        checker: CodeChecker::new(CheckerPorts {
            totp: Arc::new(FixedTotp),
            cipher: Arc::new(PrefixCipher::default()),
            store: Arc::new(store),
            hasher: Arc::new(PrefixHasher {
                busy: true,
                ..PrefixHasher::default()
            }),
            clock: Arc::<FakeClock>::clone(&clock),
            lockout: open_lockout(),
        }),
        clock,
    })
}

/// The checks of a caller who signed in 10 s ago.
pub(crate) fn recent() -> StepUp {
    step_up(Some(Duration::from_secs(10)), MemoryStore::default(), false)
}

/// The guard of a caller whose session is active.
pub(crate) fn signed_in() -> SessionGuard {
    recent().session()
}

/// The guard of a caller whose session is gone, or whose session store fails.
pub(crate) fn signed_out(session_fails: bool) -> SessionGuard {
    step_up(None, MemoryStore::default(), session_fails).session()
}
