use sqlx::ConnectOptions as _;

use super::*;

#[test]
fn a_statement_timeout_is_sent_in_whole_milliseconds() {
    assert_eq!(timeout_millis(Duration::from_millis(1500)), "1500");
    assert_eq!(timeout_millis(MIN_STATEMENT_TIMEOUT), "1");
    assert_eq!(timeout_millis(MAX_STATEMENT_TIMEOUT), "2073600000");
}

#[test]
fn a_zero_or_sub_millisecond_statement_timeout_never_disables_the_limit() {
    assert_eq!(timeout_millis(Duration::ZERO), "1");
    assert_eq!(timeout_millis(Duration::from_micros(500)), "1");
}

#[test]
fn a_statement_timeout_above_the_maximum_is_lowered_to_it() {
    assert_eq!(timeout_millis(Duration::from_hours(30 * 24)), "2073600000");
    assert_eq!(timeout_millis(Duration::MAX), "2073600000");
}

#[tokio::test]
async fn an_unparsable_url_is_rejected_without_network_access() {
    let settings = PostgresSettings {
        url: "not a url".to_owned(),
        max_connections: 1,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_millis(100),
        statement_timeout: Duration::from_secs(1),
    };

    let result = connect_lazy(&settings);

    assert!(matches!(result, Err(sqlx::Error::Configuration(_))));
}

#[tokio::test]
async fn a_valid_url_gives_a_pool_that_has_not_connected() {
    let settings = PostgresSettings {
        url: "postgres://app:unused@127.0.0.1:1/app".to_owned(),
        max_connections: 3,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_millis(100),
        statement_timeout: Duration::from_secs(1),
    };

    let pool = connect_lazy(&settings).unwrap();

    assert_eq!(pool.size(), 0);
    assert_eq!(pool.options().get_max_connections(), 3);
    assert_eq!(
        pool.options().get_acquire_timeout(),
        Duration::from_millis(100)
    );
}

fn with_cache(statement_cache_capacity: usize) -> PostgresSettings {
    PostgresSettings {
        url: "postgres://app:unused@127.0.0.1:1/app".to_owned(),
        max_connections: 1,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_millis(100),
        statement_timeout: Duration::from_secs(1),
    }
}

#[tokio::test]
async fn the_pool_keeps_the_configured_statement_cache() {
    let pool = connect_lazy(&with_cache(DEFAULT_STATEMENT_CACHE_CAPACITY)).unwrap();
    let url = pool.connect_options().to_url_lossy();

    assert!(
        url.query()
            .unwrap()
            .contains("statement-cache-capacity=100")
    );
}

#[tokio::test]
async fn a_capacity_of_zero_turns_the_statement_cache_off() {
    let pool = connect_lazy(&with_cache(0)).unwrap();
    let url = pool.connect_options().to_url_lossy();

    assert!(url.query().unwrap().contains("statement-cache-capacity=0"));
}

#[test]
fn the_default_capacity_is_the_limit_that_the_compose_pooler_sets() {
    assert_eq!(DEFAULT_STATEMENT_CACHE_CAPACITY, 100);
}

#[tokio::test]
async fn a_pool_that_has_not_connected_is_empty_and_reports_its_maximum() {
    let settings = PostgresSettings {
        url: "postgres://app:unused@127.0.0.1:1/app".to_owned(),
        max_connections: 7,
        min_connections: 0,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_secs(1),
        statement_timeout: Duration::from_secs(1),
    };
    let probe = PgPoolProbe::new(connect_lazy(&settings).unwrap());

    assert_eq!(
        probe.usage(),
        PoolUsage {
            max: 7,
            open: 0,
            idle: 0
        }
    );
}

#[tokio::test]
async fn the_floor_and_the_acquire_ping_follow_the_settings_and_the_floor_never_passes_the_maximum()
{
    let settings = |min_connections, test_before_acquire| PostgresSettings {
        url: "postgres://app:unused@127.0.0.1:1/app".to_owned(),
        max_connections: 4,
        min_connections,
        test_before_acquire,
        statement_cache_capacity: 100,
        idle_timeout: Duration::from_mins(5),
        max_lifetime: Duration::from_mins(30),
        lock_timeout: Duration::from_secs(5),
        idle_in_transaction_timeout: Duration::from_secs(30),
        acquire_timeout: Duration::from_secs(1),
        statement_timeout: Duration::from_secs(1),
    };

    let tuned = connect_lazy(&settings(2, false)).unwrap();
    let capped = connect_lazy(&settings(9, true)).unwrap();

    assert_eq!(tuned.options().get_min_connections(), 2);
    assert!(!tuned.options().get_test_before_acquire());
    assert_eq!(capped.options().get_min_connections(), 4);
    assert!(capped.options().get_test_before_acquire());
}

fn tuned() -> PostgresSettings {
    PostgresSettings {
        lock_timeout: Duration::from_millis(1500),
        idle_in_transaction_timeout: Duration::from_secs(20),
        idle_timeout: Duration::from_mins(3),
        max_lifetime: Duration::from_mins(20),
        ..with_cache(100)
    }
}

#[tokio::test]
async fn the_three_server_timeouts_are_sent_as_startup_options() {
    let pool = connect_lazy(&tuned()).unwrap();

    let options = pool.connect_options().get_options().unwrap().to_owned();

    assert_eq!(
        options,
        "-c statement_timeout=1000 -c lock_timeout=1500 -c idle_in_transaction_session_timeout=20000"
    );
}

#[tokio::test]
async fn a_zero_lock_timeout_never_disables_the_limit() {
    let settings = PostgresSettings {
        lock_timeout: Duration::ZERO,
        idle_in_transaction_timeout: Duration::MAX,
        ..tuned()
    };

    let pool = connect_lazy(&settings).unwrap();

    let options = pool.connect_options().get_options().unwrap().to_owned();
    assert!(options.contains("-c lock_timeout=1 "));
    assert!(options.ends_with("-c idle_in_transaction_session_timeout=2073600000"));
}

#[tokio::test]
async fn the_connections_are_named_for_the_role_of_the_process() {
    let web = connect_lazy(&tuned()).unwrap();
    let relay = connect_lazy_as(&tuned(), "outbox-relay").unwrap();

    assert_eq!(
        web.connect_options().get_application_name(),
        Some("user-service-web")
    );
    assert_eq!(
        relay.connect_options().get_application_name(),
        Some("user-service-outbox-relay")
    );
}

#[tokio::test]
async fn idle_connections_and_old_connections_are_closed_after_the_configured_times() {
    let pool = connect_lazy(&tuned()).unwrap();

    assert_eq!(
        pool.options().get_idle_timeout(),
        Some(Duration::from_mins(3))
    );
    assert_eq!(
        pool.options().get_max_lifetime(),
        Some(Duration::from_mins(20))
    );
}

#[test]
fn the_defaults_are_the_documented_ones() {
    assert_eq!(DEFAULT_LOCK_TIMEOUT, Duration::from_secs(5));
    assert_eq!(DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT, Duration::from_secs(30));
    assert_eq!(DEFAULT_IDLE_TIMEOUT, Duration::from_mins(5));
    assert_eq!(DEFAULT_MAX_LIFETIME, Duration::from_mins(30));
    assert_eq!(WEB_ROLE, "web");
}
