//! The Valkey adapter of the key-value port.
//!
//! One multiplexed connection is cached and dropped after a failure, so the next call connects
//! again (to the new master after a Sentinel failover). Every connect and every command has its own
//! timeout; a failure of any kind is [`KeyValueError::Unavailable`] with the configured retry hint.
//! The increment with a window is one Lua script, so it is one round trip and atomic; set-if-absent
//! is `SET .. NX PX`, which never refreshes the time to live of a live key.
//!
//! A connection that sat idle may have died silently (a restart of the server resets it without any
//! command in flight). Before it is reused after `IDLE_PROBE`, it is checked with `PING`, which is
//! safe to repeat, and replaced when the check fails; so a command that is not safe to repeat (the
//! counters, the get-and-delete, the set-if-absent) is never sent twice. The plain read and the plain
//! write are idempotent, so on a connection-level failure (the error does not show whether the
//! command reached the server) they are retried once on a fresh connection. A command that timed
//! out is not retried: a slow server stays slow, and one call stays within one connect and one
//! command timeout plus that single fast retry, which keeps the health probe inside its budget.
//!
//! A failed connect, command or `PING` is logged as its stage, a fixed reason (`timeout` or
//! `error`), the kind of the client and the milliseconds it took, never as the message of the
//! client, which can name a host or a user. A second attempt through Sentinel is one fixed line.
//! The same stage and reason are the labels of [`Counter::ValkeyCallFailures`]. It counts calls and
//! not callers: a failed `PING` that a new connection makes good is counted and fails nobody.
//!
//! Every key starts with [`KEY_NAMESPACE`]: the Valkey of the platform is shared, and the ACL user of
//! this service may touch no other key.

use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use redis::aio::MultiplexedConnection;
use redis::{FromRedisValue, Script};
use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use shared_domain::{Counter, Histogram, Label, Metrics, NoMetrics};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::telemetry::PrometheusMetrics;

mod endpoint;

pub use endpoint::{InvalidValkeyUrl, ValkeyEndpoint};

/// The increment-with-window script, loaded by its digest.
static INCREMENT: LazyLock<Script> =
    LazyLock::new(|| Script::new(include_str!("valkey/script.lua")));
static FAILURE: LazyLock<Script> =
    LazyLock::new(|| Script::new(include_str!("valkey/failure.lua")));

/// The start of every key of this service in the shared Valkey.
pub const KEY_NAMESPACE: &str = "us:";

/// The key that Valkey stores for `key`.
fn namespaced(key: &str) -> String {
    format!("{KEY_NAMESPACE}{key}")
}

/// The stages of a call, as the log and the metrics name them.
const PING: &str = "ping";
const CONNECT: &str = "connect";
const COMMAND: &str = "command";

/// The reasons of a failed call, as the log and the metrics name them.
const TIMEOUT: &str = "timeout";
const ERROR: &str = "error";

/// Exports every series of [`Counter::ValkeyCallFailures`] at 0, so that the first failure of a
/// process is an increase.
pub fn declare_metrics(metrics: &PrometheusMetrics) {
    for stage in [PING, CONNECT, COMMAND] {
        for reason in [TIMEOUT, ERROR] {
            let labels = [(Label::Stage, stage), (Label::Reason, reason)];
            metrics.declare(Counter::ValkeyCallFailures, &labels);
        }
    }
}

/// How long a connection may sit unused before it is checked with `PING` on its next use.
const IDLE_PROBE: Duration = Duration::from_secs(1);

/// Whether a connection that nothing used for `idle` is checked before it is used again.
fn needs_a_probe(idle: Duration) -> bool {
    idle > IDLE_PROBE
}

/// Whether a command may be sent again after a connection-level failure that does not show if the
/// first send reached the server.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Repeat {
    /// Sending it twice has the effect of sending it once: a read, a plain write.
    Idempotent,
    /// Sending it twice could count or consume twice.
    Never,
}

/// What to send: one command or one script invocation.
enum Call<'a> {
    Command(&'a redis::Cmd),
    Script(&'a redis::ScriptInvocation<'a>),
}

impl Call<'_> {
    async fn send(
        &self,
        mut connection: MultiplexedConnection,
    ) -> redis::RedisResult<redis::Value> {
        match self {
            Self::Command(command) => command.query_async(&mut connection).await,
            Self::Script(invocation) => invocation.invoke_async(&mut connection).await,
        }
    }
}

/// How to reach Valkey.
#[derive(Clone)]
pub struct ValkeySettings {
    /// `redis://`, `rediss://`, `redis+sentinel://` or `rediss+sentinel://` URL; the ACL user and
    /// password of the server are its credentials.
    pub url: String,
    /// Longest wait for a connection to open, a Sentinel lookup included.
    pub connect_timeout: Duration,
    /// Longest wait for one command.
    pub command_timeout: Duration,
    /// The `Retry-After` hint of an unavailable store.
    pub retry_after: Duration,
    /// PEM certificates that anchor the trust of a TLS endpoint, in place of the trust store of the
    /// host.
    pub ca_pem: Option<Vec<u8>>,
}

impl std::fmt::Debug for ValkeySettings {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ValkeySettings")
            .field("connect_timeout", &self.connect_timeout)
            .field("command_timeout", &self.command_timeout)
            .field("retry_after", &self.retry_after)
            .finish_non_exhaustive()
    }
}

/// The cached connection with its number, so that a call that used an older connection cannot drop
/// a newer one that another call cached since.
#[derive(Default)]
struct Slot {
    generation: u64,
    connection: Option<MultiplexedConnection>,
    /// When the cached connection was last handed out.
    last_used: Option<Instant>,
}

/// The key-value store in Valkey.
pub struct ValkeyStore {
    endpoint: ValkeyEndpoint,
    settings: ValkeySettings,
    slot: Mutex<Slot>,
    metrics: Arc<dyn Metrics>,
}

impl std::fmt::Debug for ValkeyStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ValkeyStore")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl ValkeyStore {
    /// A store over the URL of `settings`; it connects on its first call.
    ///
    /// # Errors
    ///
    /// [`InvalidValkeyUrl`] when the URL does not name a server or a Sentinel group.
    pub fn new(settings: ValkeySettings) -> Result<Self, InvalidValkeyUrl> {
        let endpoint = ValkeyEndpoint::parse(&settings.url)?;
        Ok(Self {
            endpoint,
            settings,
            slot: Mutex::new(Slot::default()),
            metrics: Arc::new(NoMetrics),
        })
    }

    /// Records the calls in `metrics`; a store records nothing until then.
    #[must_use]
    pub fn with_metrics(mut self, metrics: Arc<dyn Metrics>) -> Self {
        self.metrics = metrics;
        self
    }

    const fn unavailable(&self) -> KeyValueError {
        KeyValueError::Unavailable {
            retry_after: self.settings.retry_after,
        }
    }

    async fn connected(&self) -> Result<(u64, MultiplexedConnection), KeyValueError> {
        // Declared before the lock, so it is dropped after it, also when the caller is cancelled.
        let mut report = Report {
            metrics: &*self.metrics,
            entries: Vec::new(),
        };
        let connected = {
            let mut slot = self.slot.lock().await;
            self.cached_or_new(&mut slot, &mut report).await
        };
        connected.ok_or_else(|| self.unavailable())
    }

    /// The connection of `slot`, or a new one that is kept there. What failed goes to `report`.
    async fn cached_or_new(
        &self,
        slot: &mut Slot,
        report: &mut Report<'_>,
    ) -> Option<(u64, MultiplexedConnection)> {
        if let Some(connection) = slot.connection.clone() {
            let idle = slot.last_used.is_some_and(|at| needs_a_probe(at.elapsed()));
            let pinged = if idle {
                self.ping(connection.clone()).await
            } else {
                Ok(())
            };
            match pinged {
                Ok(()) => {
                    slot.last_used = Some(Instant::now());
                    return Some((slot.generation, connection));
                }
                Err(failure) => report.entries.push(Entry::Failed(failure)),
            }
            slot.connection = None;
        }
        let opened = within(
            &*self.metrics,
            CONNECT,
            self.settings.connect_timeout,
            self.endpoint.connect(
                self.settings.ca_pem.as_deref(),
                self.settings.connect_timeout,
                self.settings.command_timeout,
                || report.entries.push(Entry::SecondAttempt),
            ),
        )
        .await;
        let connection = opened
            .map_err(|failure| report.entries.push(Entry::Failed(failure)))
            .ok()?;
        slot.generation = slot.generation.wrapping_add(1);
        slot.connection = Some(connection.clone());
        slot.last_used = Some(Instant::now());
        Some((slot.generation, connection))
    }

    /// Asks an idle connection to answer `PING`.
    async fn ping(&self, mut connection: MultiplexedConnection) -> Result<(), Failure> {
        let command = redis::cmd("PING");
        let ping = command.query_async::<String>(&mut connection);
        within(&*self.metrics, PING, self.settings.command_timeout, ping)
            .await
            .map(drop)
    }

    /// Forgets the connection of `generation`, if it is still the cached one.
    async fn forget(&self, generation: u64) {
        let mut slot = self.slot.lock().await;
        slot.connection = slot
            .connection
            .take()
            .filter(|_| slot.generation != generation);
    }

    /// Runs `call` on the connection, within the command timeout, and reads the reply as `T`. A
    /// failure or a timeout drops the connection and is reported as unavailable, as is a reply of
    /// another shape. A lost connection of a command that may be `Repeat::Idempotent` is retried once
    /// on a fresh connection; a timeout, of either timer, and an error reply are not.
    async fn run<T: FromRedisValue>(
        &self,
        repeat: Repeat,
        call: Call<'_>,
    ) -> Result<T, KeyValueError> {
        let unavailable = self.unavailable();
        let value = self.exchange(repeat, &call).await?;
        T::from_redis_value(value).or(Err(unavailable))
    }

    /// Sends `call` and returns the raw reply, retrying it once as [`ValkeyStore::run`] describes.
    async fn exchange(
        &self,
        repeat: Repeat,
        call: &Call<'_>,
    ) -> Result<redis::Value, KeyValueError> {
        match self.attempt(call).await? {
            Ok(value) => Ok(value),
            Err(true) if repeat == Repeat::Idempotent => self
                .attempt(call)
                .await
                .ok()
                .and_then(Result::ok)
                .ok_or_else(|| self.unavailable()),
            Err(_) => Err(self.unavailable()),
        }
    }

    /// Sends `call` once, within the command timeout. A failure drops the connection and comes back
    /// as `Err(lost)`, where `lost` tells whether the connection was lost (see [`is_lost`]).
    async fn attempt(&self, call: &Call<'_>) -> Result<Result<redis::Value, bool>, KeyValueError> {
        let (generation, connection) = self.connected().await?;
        let answered = within(
            &*self.metrics,
            COMMAND,
            self.settings.command_timeout,
            call.send(connection),
        )
        .await;
        let failure = match answered {
            Ok(value) => return Ok(Ok(value)),
            Err(failure) => failure,
        };
        failure.report(&*self.metrics);
        self.forget(generation).await;
        Ok(Err(failure.error.as_ref().is_some_and(is_lost)))
    }

    /// Runs `script` over `keys` with `arguments`, in one round trip.
    pub(crate) async fn run_script<T: FromRedisValue>(
        &self,
        script: &Script,
        keys: &[String],
        arguments: &[String],
    ) -> Result<T, KeyValueError> {
        let mut invocation = script.prepare_invoke();
        for key in keys {
            invocation.key(namespaced(key));
        }
        for argument in arguments {
            invocation.arg(argument.as_str());
        }
        self.run(Repeat::Never, Call::Script(&invocation)).await
    }

    async fn query<T: FromRedisValue>(
        &self,
        repeat: Repeat,
        command: redis::Cmd,
    ) -> Result<T, KeyValueError> {
        self.run(repeat, Call::Command(&command)).await
    }

    async fn increment(&self, key: &str, window: Duration) -> Result<Window, KeyValueError> {
        let mut invocation = INCREMENT.key(namespaced(key));
        invocation.arg(millis(window));
        let reply: (i64, i64) = self.run(Repeat::Never, Call::Script(&invocation)).await?;
        Ok(window_of(reply))
    }

    async fn failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        let mut invocation = FAILURE.key(namespaced(counter));
        invocation
            .key(namespaced(lock))
            .arg(millis(limits.window))
            .arg(i64::try_from(limits.max_attempts).unwrap_or(i64::MAX))
            .arg(millis(limits.lock_ttl));
        let locked: i64 = self.run(Repeat::Never, Call::Script(&invocation)).await?;
        Ok(locked == 1)
    }

    async fn store_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        let mut command = redis::cmd("SET");
        command
            .arg(namespaced(key))
            .arg(value)
            .arg("PX")
            .arg(millis(ttl))
            .arg("NX");
        let stored: Option<String> = self.query(Repeat::Never, command).await?;
        Ok(stored.is_some())
    }

    async fn read(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        let mut command = redis::cmd("GET");
        command.arg(namespaced(key));
        self.query(Repeat::Idempotent, command).await
    }

    async fn remaining(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        let mut command = redis::cmd("PTTL");
        command.arg(namespaced(key));
        let left: i64 = self.query(Repeat::Idempotent, command).await?;
        Ok(left_of(left))
    }

    async fn write(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        let mut command = redis::cmd("SET");
        command
            .arg(namespaced(key))
            .arg(value)
            .arg("PX")
            .arg(millis(ttl));
        self.query::<()>(Repeat::Idempotent, command).await
    }

    async fn take(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        let mut command = redis::cmd("GETDEL");
        command.arg(namespaced(key));
        self.query(Repeat::Never, command).await
    }

    async fn remove(&self, key: &str) -> Result<bool, KeyValueError> {
        self.remove_all(&[key.to_owned()], Repeat::Never)
            .await
            .map(|removed| removed > 0)
    }

    /// Sends one `DEL` for `keys`. `repeat` says whether a lost connection may send it again: the
    /// count of a second send can be lower than that of the first, so only a caller that ignores
    /// the count asks for [`Repeat::Idempotent`].
    async fn remove_all(&self, keys: &[String], repeat: Repeat) -> Result<u64, KeyValueError> {
        let mut command = redis::cmd("DEL");
        for key in keys {
            command.arg(namespaced(key));
        }
        self.query(repeat, command).await
    }
}

/// A call that failed; `error` is `None` when the limit of the service passed first.
struct Failure {
    stage: &'static str,
    error: Option<redis::RedisError>,
    elapsed: Duration,
}

impl Failure {
    /// Why the call failed, in a fixed word.
    fn reason(&self) -> &'static str {
        if self
            .error
            .as_ref()
            .is_none_or(redis::RedisError::is_timeout)
        {
            TIMEOUT
        } else {
            ERROR
        }
    }

    /// Counts and logs the failure. Only fixed words and the kind of the client are written.
    fn report(&self, metrics: &dyn Metrics) {
        let (stage, reason) = (self.stage, self.reason());
        let labels = [(Label::Stage, stage), (Label::Reason, reason)];
        metrics.increment(Counter::ValkeyCallFailures, &labels);
        let error_kind = self
            .error
            .as_ref()
            .map(|error| tracing::field::debug(error.kind()));
        let elapsed_ms = u64::try_from(self.elapsed.as_millis()).unwrap_or(u64::MAX);
        tracing::warn!(stage, reason, error_kind, elapsed_ms, "valkey call failed");
    }
}

/// What happened while a caller held the lock of the connection.
enum Entry {
    Failed(Failure),
    /// The first attempt to reach the primary through Sentinel ran into a limit.
    SecondAttempt,
}

impl Entry {
    fn report(&self, metrics: &dyn Metrics) {
        match self {
            Self::Failed(failure) => failure.report(metrics),
            Self::SecondAttempt => log_second_attempt(),
        }
    }
}

fn log_second_attempt() {
    tracing::info!(stage = "connect", "valkey is asked a second time");
}

/// The entries of one caller. They are counted and logged when the report is dropped: after the lock
/// is free, so that a slow log sink holds no other caller back, and also when the caller is cancelled.
struct Report<'a> {
    metrics: &'a dyn Metrics,
    entries: Vec<Entry>,
}

impl Drop for Report<'_> {
    fn drop(&mut self) {
        for entry in &self.entries {
            entry.report(self.metrics);
        }
    }
}

/// Runs `call` within `limit`. The time of an answer goes to `metrics`; a failure says at which
/// `stage` and how long it took.
async fn within<T>(
    metrics: &dyn Metrics,
    stage: &'static str,
    limit: Duration,
    call: impl Future<Output = redis::RedisResult<T>>,
) -> Result<T, Failure> {
    let started = Instant::now();
    let error = match tokio::time::timeout(limit, call).await {
        Ok(Ok(value)) => {
            let seconds = started.elapsed().as_secs_f64();
            metrics.observe(
                Histogram::ValkeyCallDuration,
                &[(Label::Stage, stage)],
                seconds,
            );
            return Ok(value);
        }
        Ok(Err(error)) => Some(error),
        Err(_elapsed) => None,
    };
    Err(Failure {
        stage,
        error,
        elapsed: started.elapsed(),
    })
}

/// The duration in whole milliseconds, at least 1 (Valkey rejects a zero expiry) and at most what a
/// signed 64-bit integer holds.
fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis())
        .unwrap_or(i64::MAX)
        .max(1)
}

/// The answer of `PTTL`: the milliseconds left, -1 for a key that never expires and -2 for a key
/// that is not there.
fn left_of(milliseconds: i64) -> Option<Duration> {
    u64::try_from(milliseconds).ok().map(Duration::from_millis)
}

/// What the script answered: the count and the milliseconds left.
fn window_of((count, left): (i64, i64)) -> Window {
    Window {
        count: u64::try_from(count).unwrap_or(0),
        expires_in: Duration::from_millis(u64::try_from(left).unwrap_or(0)),
    }
}

#[async_trait::async_trait]
impl KeyValueStore for ValkeyStore {
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        self.increment(key, window).await
    }

    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        self.store_if_absent(key, value, ttl).await
    }

    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.read(key).await
    }

    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        self.remaining(key).await
    }

    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        self.write(key, value, ttl).await
    }

    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.take(key).await
    }

    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        self.failure(counter, lock, limits).await
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        self.remove(key).await
    }

    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        if keys.is_empty() {
            return Ok(0);
        }
        // The caller forgets cache keys and ignores the count, and deleting a key twice has the
        // effect of deleting it once, so a lost connection is retried once as for a plain write.
        self.remove_all(keys, Repeat::Idempotent).await
    }
}

/// Whether `error` means the connection was lost, rather than an error reply of the server or a
/// reply that did not come in time (the response timeout of the connection is an I/O error too).
fn is_lost(error: &redis::RedisError) -> bool {
    !error.is_timeout() && (error.is_io_error() || error.is_connection_dropped())
}

#[cfg(test)]
mod tests;
