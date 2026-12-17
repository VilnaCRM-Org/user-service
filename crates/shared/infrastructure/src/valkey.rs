//! The Valkey adapter of the key-value port.
//!
//! One multiplexed connection is cached and dropped after a failure, so the next call connects
//! again (to the new master after a Sentinel failover). Every connect and every command has its own
//! timeout; a failure of any kind is [`KeyValueError::Unavailable`] with the configured retry hint.
//! The increment with a window is one Lua script, so it is one round trip and atomic; set-if-absent
//! is `SET .. NX PX`, which never refreshes the time to live of a live key.

use std::sync::LazyLock;
use std::time::Duration;

use redis::aio::MultiplexedConnection;
use redis::{FromRedisValue, Script};
use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use tokio::sync::Mutex;

mod endpoint;

pub use endpoint::{InvalidValkeyUrl, ValkeyEndpoint};

/// The increment-with-window script, loaded by its digest.
static INCREMENT: LazyLock<Script> =
    LazyLock::new(|| Script::new(include_str!("valkey/script.lua")));
static FAILURE: LazyLock<Script> =
    LazyLock::new(|| Script::new(include_str!("valkey/failure.lua")));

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
}

/// The key-value store in Valkey.
pub struct ValkeyStore {
    endpoint: ValkeyEndpoint,
    settings: ValkeySettings,
    slot: Mutex<Slot>,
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
        })
    }

    const fn unavailable(&self) -> KeyValueError {
        KeyValueError::Unavailable {
            retry_after: self.settings.retry_after,
        }
    }

    async fn connected(&self) -> Result<(u64, MultiplexedConnection), KeyValueError> {
        let mut slot = self.slot.lock().await;
        if let Some(connection) = &slot.connection {
            return Ok((slot.generation, connection.clone()));
        }
        let opened = tokio::time::timeout(
            self.settings.connect_timeout,
            self.endpoint.connect(
                self.settings.ca_pem.as_deref(),
                self.settings.connect_timeout,
                self.settings.command_timeout,
            ),
        )
        .await;
        let Ok(Ok(connection)) = opened else {
            return Err(self.unavailable());
        };
        slot.generation = slot.generation.wrapping_add(1);
        slot.connection = Some(connection.clone());
        Ok((slot.generation, connection))
    }

    /// Forgets the connection of `generation`, if it is still the cached one.
    async fn forget(&self, generation: u64) {
        let mut slot = self.slot.lock().await;
        slot.connection = slot
            .connection
            .take()
            .filter(|_| slot.generation != generation);
    }

    /// Runs `operation` on the connection, within the command timeout. A failure or a timeout drops
    /// the connection and is reported as unavailable.
    async fn run<T, F>(&self, operation: F) -> Result<T, KeyValueError>
    where
        F: AsyncFnOnce(MultiplexedConnection) -> redis::RedisResult<T>,
    {
        let (generation, connection) = self.connected().await?;
        let answered =
            tokio::time::timeout(self.settings.command_timeout, operation(connection)).await;
        if let Ok(Ok(value)) = answered {
            return Ok(value);
        }
        self.forget(generation).await;
        Err(self.unavailable())
    }

    /// Runs `script` over the key `key` with `arguments`, in one round trip.
    pub(crate) async fn run_script<T: FromRedisValue>(
        &self,
        script: &Script,
        key: &str,
        arguments: &[String],
    ) -> Result<T, KeyValueError> {
        self.run(async |mut connection| {
            let mut invocation = script.key(key);
            for argument in arguments {
                invocation.arg(argument.as_str());
            }
            invocation.invoke_async(&mut connection).await
        })
        .await
    }

    async fn query<T: FromRedisValue>(&self, command: redis::Cmd) -> Result<T, KeyValueError> {
        self.run(async |mut connection| command.query_async(&mut connection).await)
            .await
    }

    async fn increment(&self, key: &str, window: Duration) -> Result<Window, KeyValueError> {
        let millis = millis(window);
        let reply: (i64, i64) = self
            .run(async |mut connection| {
                INCREMENT
                    .key(key)
                    .arg(millis)
                    .invoke_async(&mut connection)
                    .await
            })
            .await?;
        Ok(window_of(reply))
    }

    async fn failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        let locked: i64 = self
            .run(async |mut connection| {
                FAILURE
                    .key(counter)
                    .key(lock)
                    .arg(millis(limits.window))
                    .arg(i64::try_from(limits.max_attempts).unwrap_or(i64::MAX))
                    .arg(millis(limits.lock_ttl))
                    .invoke_async(&mut connection)
                    .await
            })
            .await?;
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
            .arg(key)
            .arg(value)
            .arg("PX")
            .arg(millis(ttl))
            .arg("NX");
        let stored: Option<String> = self.query(command).await?;
        Ok(stored.is_some())
    }

    async fn read(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        let mut command = redis::cmd("GET");
        command.arg(key);
        self.query(command).await
    }

    async fn write(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        let mut command = redis::cmd("SET");
        command.arg(key).arg(value).arg("PX").arg(millis(ttl));
        self.query::<()>(command).await
    }

    async fn take(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        let mut command = redis::cmd("GETDEL");
        command.arg(key);
        self.query(command).await
    }

    async fn remove(&self, key: &str) -> Result<bool, KeyValueError> {
        let mut command = redis::cmd("DEL");
        command.arg(key);
        let removed: u64 = self.query(command).await?;
        Ok(removed > 0)
    }
}

/// The duration in whole milliseconds, at least 1 (Valkey rejects a zero expiry) and at most what a
/// signed 64-bit integer holds.
fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis())
        .unwrap_or(i64::MAX)
        .max(1)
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
}

#[cfg(test)]
mod tests;
