//! Settings of the test stack and the fixtures the tests share.

use std::time::{Duration, SystemTime};

use shared_domain::Uuid;
use shared_infrastructure::valkey::ValkeySettings;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::user::{AvatarKey, User, UserRecord};

/// How many writers race in a test of an atomic guard.
pub(crate) const WRITERS: usize = 8;

#[expect(
    clippy::disallowed_methods,
    reason = "the test stack is described by the environment"
)]
fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set; run the tests through `make`"))
}

/// Settings of the Valkey of the test stack, with timeouts a loaded machine still meets.
pub(crate) fn valkey_settings() -> ValkeySettings {
    ValkeySettings {
        url: env("VALKEY_URL"),
        connect_timeout: Duration::from_secs(5),
        command_timeout: Duration::from_secs(5),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    }
}

/// Settings of a Valkey that nothing listens on: the "Valkey is down" case.
pub(crate) fn dead_valkey_settings() -> ValkeySettings {
    ValkeySettings {
        url: "redis://127.0.0.1:1".to_owned(),
        connect_timeout: Duration::from_millis(300),
        command_timeout: Duration::from_millis(300),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    }
}

/// A pool of `WRITERS` connections on the database of one test, so that the writers of a race
/// really overlap.
pub(crate) async fn busy_pool(options: PgPoolOptions, connect: PgConnectOptions) -> PgPool {
    options
        .max_connections(u32::try_from(WRITERS).unwrap())
        .connect_with(connect)
        .await
        .unwrap()
}

/// A whole-second instant, which PostgreSQL stores without rounding.
pub(crate) fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(498_514))
        .and_then(|base| base.checked_add(Duration::from_secs(seconds)))
        .unwrap()
}

pub(crate) fn id(number: u128) -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(number))
}

/// The record of a user with every optional field set.
pub(crate) fn record(number: u128, email: &str) -> UserRecord {
    UserRecord {
        id: id(number),
        email: email.to_owned(),
        initials: "AB".to_owned(),
        password_hash: "$2y$12$hash".to_owned(),
        confirmed: true,
        two_factor_enabled: true,
        two_factor_secret: Some("secret".to_owned()),
        last_accepted_totp_timestep: Some(77),
        has_password: Some(false),
        pending_email: Some("pending@example.com".to_owned()),
        avatar_key: Some(AvatarKey::parse(&format!("{}.webp", "b".repeat(32))).unwrap()),
    }
}

pub(crate) fn user(number: u128, email: &str) -> User {
    User::restore(record(number, email))
}

/// The identity and the time that a command gives to the events it raises.
pub(crate) fn context(number: u128) -> user_domain::user::EventContext {
    user_domain::user::EventContext {
        event_id: id(number.saturating_add(9_000)),
        occurred_at: at(0),
    }
}

/// Drops `table`, so that the next statement on it fails while the connection works.
pub(crate) async fn drop_table(pool: &PgPool, table: &str) {
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {table} CASCADE")))
        .execute(pool)
        .await
        .unwrap();
}

/// A revoker of the credentials of other contexts that records whom it was asked about, and fails
/// when it is built to.
#[derive(Debug, Default)]
pub(crate) struct RecordingRevoker {
    seen: std::sync::Mutex<Vec<String>>,
    fails: bool,
}

impl RecordingRevoker {
    /// A revoker that records and succeeds.
    pub(crate) fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::default()
    }

    /// A revoker that records and fails.
    pub(crate) fn failing() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            fails: true,
            ..Self::default()
        })
    }

    /// The identifiers it was asked to revoke, in order.
    pub(crate) fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl user_infrastructure::persistence::AccountCredentialsRevoker for RecordingRevoker {
    async fn revoke(
        &self,
        _connection: &mut sqlx::PgConnection,
        user_identifier: &str,
    ) -> Result<(), shared_domain::BoxError> {
        self.seen.lock().unwrap().push(user_identifier.to_owned());
        if self.fails {
            return Err("the credentials store is down".into());
        }
        Ok(())
    }
}
