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
        acquire_timeout: Duration::from_secs(30),
        statement_timeout: Duration::from_secs(5),
    }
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
