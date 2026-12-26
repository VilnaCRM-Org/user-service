//! The cap on the password and recovery-code checks of one client at once (defence in depth in
//! front of the queue of the hashers).
//!
//! The adapter of the inbound request names its client and runs the request inside [`scoped`]. A
//! hash takes a place of that client and holds it until the computation ends, on its blocking
//! thread, whether or not the request still waits for it. The hashes of one request that run at
//! once share a place. A request that had a place is not refused one at a later hash, even over
//! the cap, so that it is not cut off half-way. Work outside a request, such as a command of the service, is not counted.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};

use user_domain::credential::HashingFailed;

tokio::task_local! {
    static WORK: Arc<RequestWork>;
}

/// The name of a client, built when the request first hashes.
pub type ClientName = LazyLock<String, Box<dyn FnOnce() -> String + Send>>;

/// The places of each client. A client is forgotten with its last place, so the memory is bounded
/// by the requests in flight.
#[derive(Debug)]
pub struct ClientGate {
    max: u32,
    active: Mutex<HashMap<String, u32>>,
}

impl ClientGate {
    /// At most `max` hashing requests of one client at once.
    #[must_use]
    pub fn new(max: u32) -> Self {
        Self {
            max,
            active: Mutex::default(),
        }
    }

    /// The clients that hold a place now.
    #[must_use]
    pub fn clients(&self) -> usize {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// A place of `client`; `None` at the cap, unless the request had a place before.
    fn enter(self: &Arc<Self>, client: &str, again: bool) -> Option<Place> {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        let held = active.entry(client.to_owned()).or_insert(0);
        if !again && *held >= self.max {
            return None;
        }
        *held = held.saturating_add(1);
        drop(active);
        Some(Place {
            gate: Arc::clone(self),
            client: client.to_owned(),
        })
    }

    fn leave(&self, client: &str) {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Entry::Occupied(mut held) = active.entry(client.to_owned()) {
            *held.get_mut() = held.get().saturating_sub(1);
            if *held.get() == 0 {
                held.remove();
            }
        }
        drop(active);
    }
}

/// The place of one request of a client, given back when its last holder is dropped.
#[derive(Debug)]
pub(super) struct Place {
    gate: Arc<ClientGate>,
    client: String,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.gate.leave(&self.client);
    }
}

/// The hashing of one request.
#[derive(Debug)]
pub struct RequestWork {
    gate: Arc<ClientGate>,
    /// `None` is a client that cannot be told from others, which is not capped.
    client: Option<ClientName>,
    /// `None` until the request had a place.
    place: Mutex<Option<Weak<Place>>>,
    refused: AtomicBool,
}

impl RequestWork {
    /// The hashing of a request of `client`, counted by `gate`.
    #[must_use]
    pub fn new(gate: Arc<ClientGate>, client: Option<ClientName>) -> Arc<Self> {
        Arc::new(Self {
            gate,
            client,
            place: Mutex::default(),
            refused: AtomicBool::new(false),
        })
    }

    /// Whether a hash of the request was refused as busy, by this cap or by the queue.
    #[must_use]
    pub fn refused(&self) -> bool {
        self.refused.load(Ordering::SeqCst)
    }

    fn admit(&self) -> Result<Option<Arc<Place>>, HashingFailed> {
        let Some(client) = &self.client else {
            return Ok(None);
        };
        let mut place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        let again = place.is_some();
        let held = place.as_ref().and_then(Weak::upgrade).or_else(|| {
            let entered = self.gate.enter(client, again).map(Arc::new);
            if let Some(entered) = &entered {
                *place = Some(Arc::downgrade(entered));
            }
            entered
        });
        drop(place);
        if held.is_some() {
            return Ok(held);
        }
        self.refused.store(true, Ordering::SeqCst);
        Err(HashingFailed::busy())
    }
}

/// Runs `request` as the request that `work` counts.
pub async fn scoped<F: Future>(work: Arc<RequestWork>, request: F) -> F::Output {
    WORK.scope(work, request).await
}

/// The place of a hash of the running request, to be held until the computation ends; a busy
/// failure when the client of the request has the most.
pub(super) fn admit() -> Result<Option<Arc<Place>>, HashingFailed> {
    WORK.try_with(|work| work.admit()).unwrap_or(Ok(None))
}

/// Records that the queue of a hasher refused the running request.
pub(super) fn note_busy() {
    // Outside a request there is nothing to record.
    let _outside = WORK.try_with(|work| work.refused.store(true, Ordering::SeqCst));
}

#[cfg(test)]
mod tests;
