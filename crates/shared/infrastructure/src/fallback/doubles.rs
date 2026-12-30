//! A key-value store and buckets that can be lost and come back, and a recorder over them.

use std::future::poll_fn;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};
use shared_domain::{Clock, Metrics};
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;

use super::guard::ValkeyGuard;
use super::standby::{StandbyStore, declare_metrics};
use crate::telemetry::PrometheusMetrics;

pub(super) const CONNECT: Duration = Duration::from_millis(500);
pub(super) const COMMAND: Duration = Duration::from_millis(250);

/// How a store behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// It works.
    Up,
    /// It refuses every call.
    Down,
    /// It does what it is asked and the answer is lost.
    Mute,
    /// It never answers.
    Hang,
}

pub(super) const LOST: KeyValueError = KeyValueError::Unavailable {
    retry_after: Duration::from_secs(1),
};

/// An in-memory store with a [`Mode`] and the number of the calls that reached it.
#[derive(Debug)]
pub(super) struct Switch {
    pub(super) held: FakeKeyValueStore,
    state: Mutex<(Mode, u32)>,
    /// How many calls still work, and how many fail after them.
    failing: Mutex<(u32, u32)>,
    /// What another process writes to the next key that is removed, right before it is.
    newer: Mutex<Option<&'static str>>,
}

impl Switch {
    pub(super) fn new() -> Arc<Self> {
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(UNIX_EPOCH));
        Arc::new(Self {
            held: FakeKeyValueStore::new(clock),
            state: Mutex::new((Mode::Up, 0)),
            failing: Mutex::new((0, 0)),
            newer: Mutex::new(None),
        })
    }

    pub(super) fn turn(&self, mode: Mode) {
        self.state.lock().unwrap().0 = mode;
    }

    /// Works again after `times` calls that fail.
    pub(super) fn fail_next(&self, times: u32) {
        self.turn(Mode::Up);
        *self.failing.lock().unwrap() = (0, times);
    }

    /// Fails one call after `works` calls that work.
    pub(super) fn fail_after(&self, works: u32) {
        *self.failing.lock().unwrap() = (works, 1);
    }

    /// Writes `value` to the next key that is removed, right before it is.
    pub(super) fn replace_before_removal(&self, value: &'static str) {
        *self.newer.lock().unwrap() = Some(value);
    }

    fn overtake(&self, key: &str) {
        let newer = self.newer.lock().unwrap().take();
        if let Some(newer) = newer {
            let ttl = Duration::from_mins(15);
            self.held.set_now(key, newer, ttl).unwrap();
        }
    }

    fn fails_now(&self) -> bool {
        let mut failing = self.failing.lock().unwrap();
        let (works, fails) = *failing;
        *failing = if works > 0 {
            (works.saturating_sub(1), fails)
        } else {
            (0, fails.saturating_sub(1))
        };
        works == 0 && fails > 0
    }

    pub(super) fn calls(&self) -> u32 {
        self.state.lock().unwrap().1
    }

    /// Counts a call and answers how the store behaves for it; a store that hangs never does.
    async fn reached(&self) -> Mode {
        let mode = {
            let mut state = self.state.lock().unwrap();
            state.1 = state.1.saturating_add(1);
            state.0
        };
        let hangs = mode == Mode::Hang;
        poll_fn(|_context| {
            if hangs {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await;
        if self.fails_now() { Mode::Down } else { mode }
    }

    async fn through<T: Send>(
        &self,
        work: impl FnOnce() -> Result<T, KeyValueError> + Send,
    ) -> Result<T, KeyValueError> {
        match self.reached().await {
            Mode::Up => work(),
            Mode::Down | Mode::Hang => Err(LOST),
            Mode::Mute => work().and(Err(LOST)),
        }
    }
}

#[async_trait::async_trait]
impl KeyValueStore for Switch {
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        self.through(|| self.held.increment_with_window_now(key, window))
            .await
    }

    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        self.through(|| self.held.set_if_absent_now(key, value, ttl))
            .await
    }

    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.through(|| self.held.get_now(key)).await
    }

    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        self.through(|| self.held.expires_in_now(key)).await
    }

    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        self.through(|| self.held.set_now(key, value, ttl)).await
    }

    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.through(|| self.held.get_and_delete_now(key)).await
    }

    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        self.through(|| self.held.count_failure_now(counter, lock, limits))
            .await
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        self.through(|| {
            self.overtake(key);
            self.held.delete_now(key)
        })
        .await
    }

    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        self.through(|| self.held.delete_many_now(keys)).await
    }
}

#[async_trait::async_trait]
impl StandbyStore for Switch {
    async fn delete_value(&self, key: &str, value: &str) -> Result<bool, KeyValueError> {
        self.through(|| {
            self.overtake(key);
            let ours = self.held.get_now(key)?.as_deref() == Some(value);
            Ok(ours && self.held.delete_now(key)?)
        })
        .await
    }
}

/// Buckets that never refill, counted in the keys of the store.
#[async_trait::async_trait]
impl TokenBucketStore for Switch {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        _now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        let used = self.increment_with_window(key, spec.interval).await?.count;
        Ok(if used <= u64::from(spec.max_requests) {
            Consumption::Accepted
        } else {
            Consumption::Rejected {
                retry_after: spec.interval,
            }
        })
    }
}

/// Two stores, the breaker between them and what they record.
#[derive(Debug)]
pub(super) struct Pair {
    pub(super) valkey: Arc<Switch>,
    pub(super) database: Arc<Switch>,
    pub(super) guard: Arc<ValkeyGuard>,
    pub(super) registry: Arc<PrometheusMetrics>,
}

impl Pair {
    pub(super) fn new() -> Self {
        let registry = Arc::new(PrometheusMetrics::new());
        declare_metrics(&registry);
        let metrics: Arc<dyn Metrics> = Arc::<PrometheusMetrics>::clone(&registry);
        Self {
            valkey: Switch::new(),
            database: Switch::new(),
            guard: Arc::new(ValkeyGuard::new(CONNECT, COMMAND, metrics)),
            registry,
        }
    }

    pub(super) fn metrics(&self) -> Arc<dyn Metrics> {
        Arc::<PrometheusMetrics>::clone(&self.registry)
    }

    /// The value of the series that is written as `series`.
    pub(super) fn sample(&self, series: &str) -> String {
        let start = format!("{series} ");
        self.registry
            .render()
            .lines()
            .find_map(|line| line.strip_prefix(&start).map(str::to_owned))
            .unwrap()
    }

    /// Fails calls of Valkey until the breaker is open.
    pub(super) async fn open(&self) {
        for _ in 0..5 {
            self.guard
                .call(async { Err::<(), _>(LOST) })
                .await
                .unwrap_err();
        }
    }
}
