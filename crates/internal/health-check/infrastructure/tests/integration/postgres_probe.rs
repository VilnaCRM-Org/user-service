use std::time::Duration;

use health_check_domain::{Dependency, HealthProbe as _};
use health_check_infrastructure::PostgresProbe;
use shared_infrastructure::persistence::{PostgresSettings, connect_lazy};
use tokio::time::Instant;

use crate::support;

/// How long a healthy database may take to pass the probe once the test run has started.
const READINESS: Duration = Duration::from_secs(5);

/// How long the test waits between two checks while the database is not ready.
const READINESS_POLL: Duration = Duration::from_millis(100);

/// Runs the probe until it passes or `READINESS` is over, and returns the last answer.
///
/// Through PgBouncer in transaction mode the first statements of a run that starts every test at
/// once can lose the unnamed prepared statement of the probe: the pooler hands the server
/// connection to another client between the parse and the bind of `SELECT 1`, and PostgreSQL
/// answers `26000 unnamed prepared statement does not exist`. The condition is transient, the
/// probe of a pod is repeated by the kubelet, and the probe has to report it as a failure, so the
/// test waits for the pooler to settle instead of changing the probe.
async fn check_when_ready(probe: &PostgresProbe) -> Result<(), shared_domain::BoxError> {
    let deadline = Instant::now() + READINESS;
    loop {
        let result = probe.check().await;
        if result.is_ok() || Instant::now() >= deadline {
            return result;
        }
        tokio::time::sleep(READINESS_POLL).await;
    }
}

#[tokio::test]
async fn a_healthy_database_passes() {
    let pool = connect_lazy(&support::postgres_settings()).unwrap();
    let probe = PostgresProbe::new(pool);

    let result = check_when_ready(&probe).await;

    assert!(result.is_ok(), "{result:?}");
    assert_eq!(probe.dependency(), Dependency::Database);
}

#[tokio::test]
async fn an_unreachable_database_fails_within_the_acquire_timeout_plus_one_second() {
    let acquire_timeout = Duration::from_millis(500);
    let settings = PostgresSettings {
        url: support::DEAD_DATABASE_URL.to_owned(),
        acquire_timeout,
        ..support::postgres_settings()
    };
    let probe = PostgresProbe::new(connect_lazy(&settings).unwrap());
    let started = Instant::now();

    let result = tokio::time::timeout(Duration::from_secs(10), probe.check())
        .await
        .expect("the probe must give up on its own");

    assert!(result.is_err());
    assert!(started.elapsed() < acquire_timeout + Duration::from_secs(1));
}
