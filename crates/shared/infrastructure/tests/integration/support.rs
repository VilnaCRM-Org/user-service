//! Settings of the test stack (PostgreSQL), read from the environment the Make targets export.

use std::time::Duration;

use shared_infrastructure::persistence::PostgresSettings;

/// URL that nothing listens on: the "unreachable database" case. No container is stopped.
pub(crate) const DEAD_DATABASE_URL: &str = "postgres://app:unused@127.0.0.1:1/app";

#[expect(
    clippy::disallowed_methods,
    reason = "the test stack is described by the environment"
)]
fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set; run the tests through `make`"))
}

/// Settings of the test database `app_test`. The acquire timeout also covers opening the first
/// connection, so it is long: a test that must succeed does not depend on the speed of the machine.
pub(crate) fn postgres_settings() -> PostgresSettings {
    PostgresSettings {
        url: env("DATABASE_URL"),
        max_connections: 2,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_secs(30),
        statement_timeout: Duration::from_secs(5),
    }
}

/// The same settings over a direct connection to the database, also when `DATABASE_URL` names the
/// pooler: the port of the database (`DB_PORT`) takes its place.
pub(crate) fn direct_postgres_settings() -> PostgresSettings {
    let mut settings = postgres_settings();
    if behind_the_pooler() {
        let (pooler, direct) = (pooler_port(), env("DB_PORT"));
        settings.url = settings
            .url
            .replacen(&format!(":{pooler}/"), &format!(":{direct}/"), 1);
    }
    settings
}

/// Whether `DATABASE_URL` names the `PgBouncer` of the compose stack (`make integration-tests-pooler`)
/// and not the database itself.
pub(crate) fn behind_the_pooler() -> bool {
    env("DATABASE_URL").contains(&format!(":{}/", pooler_port()))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test stack is described by the environment"
)]
fn pooler_port() -> String {
    std::env::var("POOLER_PORT").unwrap_or_else(|_| "6432".to_owned())
}

/// The URL of the Valkey of the test stack.
pub(crate) fn valkey_url() -> String {
    env("VALKEY_URL")
}

/// Settings of the Valkey of the test stack, with timeouts a loaded machine still meets.
pub(crate) fn valkey_settings() -> shared_infrastructure::valkey::ValkeySettings {
    shared_infrastructure::valkey::ValkeySettings {
        url: valkey_url(),
        connect_timeout: Duration::from_secs(5),
        command_timeout: Duration::from_secs(5),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    }
}

/// Settings of the avatar bucket of the test stack (`MinIO`), read from the environment the Make
/// targets export.
pub(crate) fn bucket_settings(prefix: &str) -> shared_infrastructure::storage::S3Settings {
    shared_infrastructure::storage::S3Settings {
        endpoint: Some(env("AVATAR_S3_ENDPOINT")),
        region: "auto".to_owned(),
        bucket: env("AVATAR_S3_BUCKET"),
        access_key_id: env("AVATAR_S3_ACCESS_KEY_ID"),
        secret_access_key: env("AVATAR_S3_SECRET_ACCESS_KEY"),
        path_style: true,
        prefix: prefix.to_owned(),
        timeout: Duration::from_secs(10),
    }
}

/// The OFREP URL of the GO Feature Flag relay of the test stack.
pub(crate) fn flags_url() -> String {
    env("FEATURE_FLAGS_OFREP_URL")
}

/// `host:port` of the Valkey of the stack that has ACL users and no default user.
pub(crate) fn valkey_acl_addr() -> String {
    env("VALKEY_ACL_ADDR")
}

/// `host:port` of the Valkey of the stack that speaks TLS only.
pub(crate) fn valkey_tls_addr() -> String {
    env("VALKEY_TLS_ADDR")
}
