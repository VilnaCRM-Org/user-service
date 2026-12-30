use rstest::rstest;

use super::*;
use crate::config::app::AppArgs;
use crate::config::auth::AuthArgs;
use crate::config::avatars::AvatarsArgs;
use crate::config::catalogue::{GROUPS, Raw as _};
use crate::config::kafka::KafkaArgs;
use crate::config::limits::{LIMITER_NAMES, RATE_LIMITS};
use crate::config::mail::MailArgs;
use crate::config::rules::{DEVELOPMENT_FRONTEND_BASE_URL, DEVELOPMENT_SECRETS};
use crate::config::valkey::ValkeyArgs;

/// The object-store endpoint of the smallest production configuration (Cloudflare R2).
const R2_ENDPOINT: &str = "https://account.r2.cloudflarestorage.com";

/// A production database URL: a strong password and TLS.
const SECURE_DATABASE_URL: &str =
    "postgres://app:a-production-password@localhost:5432/app?sslmode=require";

/// The smallest configuration that production accepts: the database, the frontend origin and the
/// four keys.
fn valid() -> ServeArgs {
    ServeArgs {
        database: DatabaseArgs {
            url: Some(SECURE_DATABASE_URL.to_owned()),
            ..DatabaseArgs::default()
        },
        valkey: ValkeyArgs {
            url: some("rediss://valkey:6379/0"),
            ..ValkeyArgs::default()
        },
        app: AppArgs {
            secret: some("a-production-application-secret-of-32-bytes"),
            frontend_base_url: some("https://app.example.com"),
            ..AppArgs::default()
        },
        auth: AuthArgs {
            oauth_encryption_key: some("a-production-oauth-encryption-key"),
            two_factor_encryption_key: some("MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY="),
            ..AuthArgs::default()
        },
        mail: MailArgs {
            payload_encryption_key: some("a-production-mail-payload-key-of-32-bytes"),
            smtp_encryption: some("starttls"),
            ..MailArgs::default()
        },
        kafka: KafkaArgs {
            security_protocol: some("ssl"),
            ..KafkaArgs::default()
        },
        avatars: AvatarsArgs {
            s3_endpoint: some(R2_ENDPOINT),
            ..AvatarsArgs::default()
        },
        ..ServeArgs::default()
    }
}

fn some(value: &str) -> Option<String> {
    Option::from(value.to_owned())
}

fn problems(args: ServeArgs) -> Vec<(&'static str, String)> {
    Config::from_args(args)
        .unwrap_err()
        .problems()
        .iter()
        .map(|problem| (problem.variable, problem.reason.clone()))
        .collect()
}

fn variables(args: ServeArgs) -> Vec<&'static str> {
    problems(args)
        .into_iter()
        .map(|(variable, _reason)| variable)
        .collect()
}

#[test]
fn the_defaults_are_the_documented_ones() {
    let config = Config::from_args(valid()).unwrap();

    assert_eq!(config.app_env, AppEnv::Prod);
    assert_eq!(config.host, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    assert_eq!(config.port, 8081);
    assert_eq!(config.management_port, 9090);
    assert_eq!(config.log_level, "info");
    assert_eq!(
        config.database.url,
        "postgres://app:a-production-password@localhost:5432/app?sslmode=require"
    );
    assert_eq!(config.database.max_connections, 10);
    assert_eq!(config.database.min_connections, 0);
    assert!(config.database.test_before_acquire);
    assert_eq!(config.database.statement_cache_capacity, 100);
    assert_eq!(config.database.lock_timeout, Duration::from_secs(5));
    assert_eq!(
        config.database.idle_in_transaction_timeout,
        Duration::from_secs(30)
    );
    assert_eq!(config.database.idle_timeout, Duration::from_mins(5));
    assert_eq!(config.database.max_lifetime, Duration::from_mins(30));
    assert_eq!(config.database.acquire_timeout, Duration::from_secs(2));
    assert_eq!(config.database.statement_timeout, Duration::from_secs(5));
    assert_eq!(config.health_probe_timeout, Duration::from_secs(3));
    assert_eq!(config.request_timeout, Duration::from_secs(10));
    assert_eq!(config.header_read_timeout, Duration::from_secs(10));
    assert_eq!(config.max_body_bytes, 65_536);
    assert_eq!(config.shutdown_grace_period, Duration::from_secs(10));
}

#[test]
fn every_variable_accepts_a_valid_value() {
    let args = ServeArgs {
        app_env: some("dev"),
        app_host: some("127.0.0.1"),
        app_port: some("9000"),
        app_management_port: some("9100"),
        log_level: some("service=debug,warn"),
        database: DatabaseArgs {
            url: some("postgresql://u:p@db:5433/name"),
            max_connections: some("25"),
            min_connections: some("5"),
            test_before_acquire: some("false"),
            statement_cache_capacity: some("50"),
            pooled: some("true"),
            lock_timeout: some("2s"),
            idle_in_transaction_timeout: some("10s"),
            idle_timeout: some("2m"),
            max_lifetime: some("1h"),
            acquire_timeout: some("1s"),
            statement_timeout: some("750ms"),
        },
        health_probe_timeout: some("4s"),
        http_request_timeout: some("1m"),
        http_header_read_timeout: some("3s"),
        http_max_body_bytes: some("2048"),
        shutdown_grace_period: some("15s"),
        ..ServeArgs::default()
    };

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.app_env, AppEnv::Dev);
    assert_eq!(config.host, IpAddr::from([127, 0, 0, 1]));
    assert_eq!(config.port, 9000);
    assert_eq!(config.management_port, 9100);
    assert_eq!(config.log_level, "service=debug,warn");
    assert_eq!(config.database.url, "postgresql://u:p@db:5433/name");
    assert_eq!(config.database.max_connections, 25);
    assert_eq!(config.database_pooling.declared, Some(true));
    assert_eq!(config.database.min_connections, 5);
    assert!(!config.database.test_before_acquire);
    assert_eq!(config.database.statement_cache_capacity, 50);
    assert_eq!(config.database.lock_timeout, Duration::from_secs(2));
    assert_eq!(
        config.database.idle_in_transaction_timeout,
        Duration::from_secs(10)
    );
    assert_eq!(config.database.idle_timeout, Duration::from_mins(2));
    assert_eq!(config.database.max_lifetime, Duration::from_hours(1));
    assert_eq!(config.database.acquire_timeout, Duration::from_secs(1));
    assert_eq!(
        config.database.statement_timeout,
        Duration::from_millis(750)
    );
    assert_eq!(config.health_probe_timeout, Duration::from_secs(4));
    assert_eq!(config.request_timeout, Duration::from_secs(60));
    assert_eq!(config.header_read_timeout, Duration::from_secs(3));
    assert_eq!(config.max_body_bytes, 2048);
    assert_eq!(config.shutdown_grace_period, Duration::from_secs(15));
}

#[rstest]
#[case("dev", AppEnv::Dev)]
#[case("test", AppEnv::Test)]
#[case("prod", AppEnv::Prod)]
fn app_env_accepts_its_three_values(#[case] raw: &str, #[case] expected: AppEnv) {
    let args = ServeArgs {
        app_env: some(raw),
        ..valid()
    };

    assert_eq!(Config::from_args(args).unwrap().app_env, expected);
}

#[rstest]
#[case("staging")]
#[case("")]
#[case("Dev")]
fn app_env_rejects_anything_else(#[case] raw: &str) {
    let args = ServeArgs {
        app_env: some(raw),
        ..valid()
    };

    assert_eq!(
        problems(args),
        [("APP_ENV", "must be one of dev, test, prod".to_owned())]
    );
}

#[rstest]
#[case("::1")]
#[case("10.1.2.3")]
fn app_host_accepts_ip_addresses(#[case] raw: &str) {
    let args = ServeArgs {
        app_host: some(raw),
        ..valid()
    };

    assert_eq!(
        Config::from_args(args).unwrap().host,
        raw.parse::<IpAddr>().unwrap()
    );
}

#[rstest]
#[case("localhost")]
#[case("")]
#[case("256.1.1.1")]
fn app_host_rejects_what_is_not_an_ip_address(#[case] raw: &str) {
    let args = ServeArgs {
        app_host: some(raw),
        ..valid()
    };

    assert_eq!(
        problems(args),
        [("APP_HOST", "must be an IP address".to_owned())]
    );
}

#[rstest]
#[case("0", 0)]
#[case("65535", 65535)]
fn app_port_accepts_the_whole_range(#[case] raw: &str, #[case] expected: u16) {
    let args = ServeArgs {
        app_port: some(raw),
        ..valid()
    };

    assert_eq!(Config::from_args(args).unwrap().port, expected);
}

#[rstest]
#[case("65536")]
#[case("99999")]
#[case("-1")]
#[case("eighty")]
#[case("")]
fn app_port_rejects_the_rest(#[case] raw: &str) {
    let args = ServeArgs {
        app_port: some(raw),
        ..valid()
    };

    assert_eq!(
        problems(args),
        [("APP_PORT", "must be an integer from 0 to 65535".to_owned())]
    );
}

#[rstest]
#[case("debug")]
#[case("warn,service=trace")]
fn log_level_accepts_filter_directives(#[case] raw: &str) {
    let args = ServeArgs {
        log_level: some(raw),
        ..valid()
    };

    assert_eq!(Config::from_args(args).unwrap().log_level, raw);
}

#[rstest]
#[case("service=loud")]
#[case("info,=debug")]
fn log_level_rejects_invalid_directives(#[case] raw: &str) {
    let args = ServeArgs {
        log_level: some(raw),
        ..valid()
    };

    assert_eq!(variables(args), ["LOG_LEVEL"]);
}

#[test]
fn the_database_url_is_required() {
    let args = ServeArgs {
        database: DatabaseArgs::default(),
        ..valid()
    };

    assert_eq!(problems(args), [("DATABASE_URL", "is required".to_owned())]);
}

#[test]
fn a_blank_required_variable_is_reported_as_empty() {
    let args = ServeArgs {
        database: DatabaseArgs {
            url: some("  "),
            ..DatabaseArgs::default()
        },
        ..valid()
    };

    assert_eq!(
        problems(args),
        [("DATABASE_URL", "must not be empty".to_owned())]
    );
}

#[rstest]
#[case("mysql://user:hunter2@h/db")]
#[case("not a url")]
#[case("http://localhost/db")]
#[case("")]
fn the_database_url_must_be_a_postgres_url_and_is_never_echoed(#[case] raw: &str) {
    let args = ServeArgs {
        database: DatabaseArgs {
            url: some(raw),
            ..DatabaseArgs::default()
        },
        ..valid()
    };

    let found = problems(args);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_URL");
    assert!(!found[0].1.contains("hunter2"));
}

#[rstest]
#[case("1", 1)]
#[case("100", 100)]
fn database_max_connections_accepts_its_bounds(#[case] raw: &str, #[case] expected: u32) {
    let args = ServeArgs {
        database: DatabaseArgs {
            max_connections: some(raw),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        Config::from_args(args).unwrap().database.max_connections,
        expected
    );
}

#[rstest]
#[case("0")]
#[case("101")]
#[case("-1")]
#[case("many")]
fn database_max_connections_rejects_values_outside_the_range(#[case] raw: &str) {
    let args = ServeArgs {
        database: DatabaseArgs {
            max_connections: some(raw),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        problems(args),
        [(
            "DATABASE_MAX_CONNECTIONS",
            "must be an integer from 1 to 100".to_owned()
        )]
    );
}

#[test]
fn the_pool_floor_and_the_acquire_ping_are_configurable() {
    let args = ServeArgs {
        database: DatabaseArgs {
            max_connections: some("8"),
            min_connections: some("8"),
            test_before_acquire: some("false"),
            ..valid().database
        },
        ..valid()
    };

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.database.min_connections, 8);
    assert!(!config.database.test_before_acquire);
}

#[test]
fn a_pool_floor_above_the_maximum_or_out_of_range_is_reported() {
    let above = ServeArgs {
        database: DatabaseArgs {
            max_connections: some("4"),
            min_connections: some("5"),
            ..valid().database
        },
        ..valid()
    };
    let out_of_range = ServeArgs {
        database: DatabaseArgs {
            min_connections: some("101"),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        problems(above),
        [(
            "DATABASE_MIN_CONNECTIONS",
            "must not be above DATABASE_MAX_CONNECTIONS".to_owned()
        )]
    );
    assert_eq!(
        problems(out_of_range),
        [(
            "DATABASE_MIN_CONNECTIONS",
            "must be an integer from 0 to 100".to_owned()
        )]
    );
}

#[rstest]
#[case("0", 0)]
#[case("1000", 1000)]
fn the_statement_cache_capacity_accepts_its_bounds(#[case] raw: &str, #[case] expected: usize) {
    let args = ServeArgs {
        database: DatabaseArgs {
            statement_cache_capacity: some(raw),
            pooled: some("false"),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        Config::from_args(args)
            .unwrap()
            .database
            .statement_cache_capacity,
        expected
    );
}

#[rstest]
#[case("1001")]
#[case("-1")]
#[case("many")]
fn the_statement_cache_capacity_rejects_values_outside_the_range(#[case] raw: &str) {
    let args = ServeArgs {
        database: DatabaseArgs {
            statement_cache_capacity: some(raw),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        problems(args),
        [(
            "DATABASE_STATEMENT_CACHE_CAPACITY",
            "must be an integer from 0 to 1000".to_owned()
        )]
    );
}

/// A production database URL that goes through the pooler.
const POOLER_DATABASE_URL: &str =
    "postgres://app:a-production-password@user-service-pooler:5432/app?sslmode=require";

fn with_cache(url: &str, capacity: &str) -> ServeArgs {
    ServeArgs {
        database: DatabaseArgs {
            url: some(url),
            statement_cache_capacity: some(capacity),
            ..valid().database
        },
        ..valid()
    }
}

#[test]
fn a_statement_cache_of_zero_is_refused_behind_the_pooler() {
    let found = problems(with_cache(POOLER_DATABASE_URL, "0"));

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_STATEMENT_CACHE_CAPACITY");
    assert!(found[0].1.contains("must not be 0"));
    assert!(found[0].1.contains("pooler"));
    assert!(found[0].1.contains("unnamed prepared statements"));
}

#[test]
fn a_statement_cache_of_zero_is_refused_on_the_pooler_port() {
    let url = "postgres://app:a-production-password@database:6432/app?sslmode=require";

    assert_eq!(
        variables(with_cache(url, "0")),
        ["DATABASE_STATEMENT_CACHE_CAPACITY"]
    );
}

#[test]
fn a_statement_cache_of_zero_is_accepted_on_a_direct_url_that_declares_it() {
    let mut args = with_cache(SECURE_DATABASE_URL, "0");
    args.database.pooled = some("false");

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.database.statement_cache_capacity, 0);
}

#[test]
fn prod_refuses_a_statement_cache_of_zero_unless_the_url_is_declared_direct() {
    let found = problems(with_cache(SECURE_DATABASE_URL, "0"));

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_STATEMENT_CACHE_CAPACITY");
    assert!(found[0].1.contains("DATABASE_POOLED=false"));
}

#[test]
fn outside_prod_a_statement_cache_of_zero_needs_no_declaration() {
    let mut args = with_cache(SECURE_DATABASE_URL, "0");
    args.app_env = some("dev");

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.database.statement_cache_capacity, 0);
    assert_eq!(config.database_pooling.declared, None);
    assert!(!config.database_pooling.effective);
}

#[test]
fn a_declared_pooler_refuses_a_statement_cache_of_zero_whatever_the_host_is_called() {
    let mut args = with_cache(SECURE_DATABASE_URL, "0");
    args.app_env = some("dev");
    args.database.pooled = some("true");

    assert_eq!(variables(args), ["DATABASE_STATEMENT_CACHE_CAPACITY"]);
}

#[test]
fn a_declared_direct_connection_overrides_the_pooler_guess() {
    let mut args = with_cache(POOLER_DATABASE_URL, "0");
    args.database.pooled = some("false");

    let config = Config::from_args(args).unwrap();

    assert_eq!(
        config.database_pooling,
        DatabasePooling {
            declared: Some(false),
            effective: false
        }
    );
}

#[test]
fn the_pooling_is_guessed_when_nothing_is_declared() {
    let guessed = Config::from_args(with_cache(POOLER_DATABASE_URL, "100")).unwrap();

    assert_eq!(
        guessed.database_pooling,
        DatabasePooling {
            declared: None,
            effective: true
        }
    );
}

#[test]
fn database_pooled_must_be_true_or_false() {
    let mut args = valid();
    args.database.pooled = some("maybe");

    let found = problems(args);

    assert_eq!(
        found,
        [("DATABASE_POOLED", "must be true or false".to_owned())]
    );
}

#[rstest]
#[case("1")]
#[case("100")]
#[case("1000")]
fn a_statement_cache_above_zero_is_accepted_behind_the_pooler(#[case] capacity: &str) {
    let config = Config::from_args(with_cache(POOLER_DATABASE_URL, capacity)).unwrap();

    assert_eq!(
        config.database.statement_cache_capacity,
        capacity.parse::<usize>().unwrap()
    );
}

#[test]
fn the_default_statement_cache_is_accepted_behind_the_pooler() {
    let args = ServeArgs {
        database: DatabaseArgs {
            url: some(POOLER_DATABASE_URL),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        Config::from_args(args)
            .unwrap()
            .database
            .statement_cache_capacity,
        100
    );
}

#[rstest]
#[case("0", "1ms", "24d")]
#[case("25d", "1ms", "24d")]
fn the_server_side_timeouts_reject_zero_and_more_than_24_days(
    #[case] raw: &str,
    #[case] low: &str,
    #[case] high: &str,
) {
    let args = ServeArgs {
        database: DatabaseArgs {
            lock_timeout: some(raw),
            idle_in_transaction_timeout: some(raw),
            ..valid().database
        },
        ..valid()
    };
    let reason = format!("must be a duration from {low} to {high}");

    assert_eq!(
        problems(args),
        [
            ("DATABASE_LOCK_TIMEOUT", reason.clone()),
            ("DATABASE_IDLE_IN_TRANSACTION_TIMEOUT", reason)
        ]
    );
}

#[rstest]
#[case("0s")]
#[case("25h")]
fn the_connection_lifetimes_reject_zero_and_more_than_a_day(#[case] raw: &str) {
    let args = ServeArgs {
        database: DatabaseArgs {
            idle_timeout: some(raw),
            max_lifetime: some(raw),
            ..valid().database
        },
        ..valid()
    };
    let reason = "must be a duration from 1s to 24h".to_owned();

    assert_eq!(
        problems(args),
        [
            ("DATABASE_IDLE_TIMEOUT", reason.clone()),
            ("DATABASE_MAX_LIFETIME", reason)
        ]
    );
}

#[test]
fn an_unparsable_acquire_ping_flag_names_its_variable() {
    let args = ServeArgs {
        database: DatabaseArgs {
            test_before_acquire: some("maybe"),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        problems(args),
        [(
            "DATABASE_TEST_BEFORE_ACQUIRE",
            "must be true or false".to_owned()
        )]
    );
}

#[test]
fn an_unparsable_duration_names_its_variable() {
    let args = ServeArgs {
        database: DatabaseArgs {
            acquire_timeout: some("soon"),
            statement_timeout: some("5"),
            ..valid().database
        },
        health_probe_timeout: some("fast"),
        http_request_timeout: some("1 fortnight"),
        http_header_read_timeout: some("1 fortnight"),
        shutdown_grace_period: some("later"),
        ..valid()
    };

    let found = problems(args);

    assert_eq!(
        found
            .iter()
            .map(|(variable, _)| *variable)
            .collect::<Vec<_>>(),
        [
            "DATABASE_ACQUIRE_TIMEOUT",
            "DATABASE_STATEMENT_TIMEOUT",
            "HEALTH_PROBE_TIMEOUT",
            "HTTP_REQUEST_TIMEOUT",
            "HTTP_HEADER_READ_TIMEOUT",
            "SHUTDOWN_GRACE_PERIOD",
        ]
    );
    assert!(
        found
            .iter()
            .all(|(_, reason)| reason == "must be a duration such as 500ms, 2s or 1m")
    );
}

#[test]
fn the_migrate_wait_timeout_defaults_to_thirty_seconds() {
    let args = MigrateArgs {
        app_env: None,
        database: valid().database,
        migration_url: None,
        wait_timeout: None,
        action: None,
    };

    let settings = MigrateSettings::from_args(&args).unwrap();

    assert_eq!(settings.wait_timeout, Duration::from_secs(30));
    assert_eq!(
        settings.database.url,
        "postgres://app:a-production-password@localhost:5432/app?sslmode=require"
    );
}

#[rstest]
#[case("1024", 1024)]
#[case("10485760", 10_485_760)]
fn http_max_body_bytes_accepts_its_bounds(#[case] raw: &str, #[case] expected: usize) {
    let args = ServeArgs {
        http_max_body_bytes: some(raw),
        ..valid()
    };

    assert_eq!(Config::from_args(args).unwrap().max_body_bytes, expected);
}

#[rstest]
#[case("1023")]
#[case("10485761")]
#[case("big")]
fn http_max_body_bytes_rejects_values_outside_the_range(#[case] raw: &str) {
    let args = ServeArgs {
        http_max_body_bytes: some(raw),
        ..valid()
    };

    assert_eq!(
        problems(args),
        [(
            "HTTP_MAX_BODY_BYTES",
            "must be an integer from 1024 to 10485760".to_owned()
        )]
    );
}

fn timeouts(acquire: &str, command: &str, probe: &str, request: &str) -> ServeArgs {
    ServeArgs {
        database: DatabaseArgs {
            acquire_timeout: some(acquire),
            ..valid().database
        },
        valkey: ValkeyArgs {
            command_timeout: some(command),
            ..valid().valkey
        },
        health_probe_timeout: some(probe),
        http_request_timeout: some(request),
        ..valid()
    }
}

#[test]
fn the_probe_timeout_may_equal_the_acquire_and_command_timeouts() {
    assert!(Config::from_args(timeouts("3s", "3s", "3s", "4s")).is_ok());
}

#[test]
fn the_probe_timeout_below_the_acquire_timeout_is_reported() {
    assert_eq!(
        problems(timeouts("4s", "2s", "3s", "10s")),
        [(
            "HEALTH_PROBE_TIMEOUT",
            "must not be shorter than DATABASE_ACQUIRE_TIMEOUT".to_owned()
        )]
    );
}

#[test]
fn the_probe_timeout_below_the_valkey_command_timeout_is_reported() {
    assert_eq!(
        problems(timeouts("2s", "4s", "3s", "10s")),
        [(
            "HEALTH_PROBE_TIMEOUT",
            "must not be shorter than VALKEY_COMMAND_TIMEOUT".to_owned()
        )]
    );
}

fn with_valkey_connect_timeout(connect: &str) -> ServeArgs {
    let mut args = timeouts("2s", "2s", "3s", "10s");
    args.valkey.connect_timeout = some(connect);
    args
}

#[test]
fn the_probe_timeout_may_equal_the_valkey_connect_timeout() {
    assert!(Config::from_args(with_valkey_connect_timeout("3s")).is_ok());
}

#[test]
fn the_probe_timeout_below_the_valkey_connect_timeout_is_reported() {
    assert_eq!(
        problems(with_valkey_connect_timeout("3001ms")),
        [(
            "HEALTH_PROBE_TIMEOUT",
            "must not be shorter than VALKEY_CONNECT_TIMEOUT".to_owned()
        )]
    );
}

#[test]
fn the_request_timeout_must_exceed_the_probe_timeout() {
    assert_eq!(
        problems(timeouts("2s", "2s", "3s", "3s")),
        [(
            "HTTP_REQUEST_TIMEOUT",
            "must be longer than HEALTH_PROBE_TIMEOUT".to_owned()
        )]
    );
    assert!(Config::from_args(timeouts("2s", "2s", "3s", "3001ms")).is_ok());
}

fn with_lease(lease: &str, delivery: &str) -> ServeArgs {
    ServeArgs {
        kafka: KafkaArgs {
            outbox_lease: some(lease),
            delivery_timeout: some(delivery),
            ..valid().kafka
        },
        ..valid()
    }
}

#[test]
fn the_outbox_lease_must_outlast_the_delivery_timeout() {
    let reported = [(
        "OUTBOX_LEASE_MS",
        "must be longer than KAFKA_DELIVERY_TIMEOUT_MS".to_owned(),
    )];

    assert_eq!(problems(with_lease("5000", "5000")), reported);
    assert_eq!(problems(with_lease("4999", "5000")), reported);
    assert!(Config::from_args(with_lease("5001", "5000")).is_ok());
    assert!(Config::from_args(valid()).is_ok());
}

#[test]
fn an_outbox_lease_of_zero_is_refused() {
    assert_eq!(variables(with_lease("0", "5000")), ["OUTBOX_LEASE_MS"]);
}

#[test]
fn a_worker_refuses_an_outbox_lease_that_does_not_outlast_the_delivery_timeout() {
    let args = WorkerArgs {
        kafka: KafkaArgs {
            outbox_lease: some("5000"),
            ..KafkaArgs::default()
        },
        ..worker_with(ManagementArgs::default())
    };

    let errors = WorkerSettings::from_args(&args).err().unwrap();

    assert_eq!(errors.problems().len(), 1);
    assert_eq!(errors.problems()[0].variable, "OUTBOX_LEASE_MS");
    assert!(WorkerSettings::from_args(&worker_with(ManagementArgs::default())).is_ok());
}

#[rstest]
#[case::zero("0s")]
#[case::bare_zero("0")]
#[case::below_a_millisecond("500us")]
#[case::above_the_range("30d")]
#[case::just_above_the_range("24d 1s")]
fn a_statement_timeout_outside_one_millisecond_to_24_days_is_rejected(#[case] value: &str) {
    let args = ServeArgs {
        database: DatabaseArgs {
            statement_timeout: some(value),
            ..valid().database
        },
        ..valid()
    };

    assert_eq!(
        problems(args),
        [(
            "DATABASE_STATEMENT_TIMEOUT",
            "must be a duration from 1ms to 24d".to_owned()
        )]
    );
}

#[rstest]
#[case::lower_bound("1ms", Duration::from_millis(1))]
#[case::upper_bound("24d", Duration::from_hours(24 * 24))]
#[case::default_like("5s", Duration::from_secs(5))]
fn a_statement_timeout_inside_the_range_is_accepted(
    #[case] value: &str,
    #[case] expected: Duration,
) {
    let args = ServeArgs {
        database: DatabaseArgs {
            statement_timeout: some(value),
            ..valid().database
        },
        ..valid()
    };

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.database.statement_timeout, expected);
}

#[test]
fn a_timeout_above_its_prd_ceiling_is_accepted() {
    let args = ServeArgs {
        database: DatabaseArgs {
            acquire_timeout: some("1m"),
            statement_timeout: some("10m"),
            ..valid().database
        },
        health_probe_timeout: some("2m"),
        http_request_timeout: some("5m"),
        shutdown_grace_period: some("10m"),
        http_max_body_bytes: some("10485760"),
        ..valid()
    };

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.database.acquire_timeout, Duration::from_secs(60));
    assert_eq!(config.health_probe_timeout, Duration::from_secs(120));
    assert_eq!(config.shutdown_grace_period, Duration::from_secs(600));
}

#[test]
fn a_rule_between_two_variables_is_skipped_when_one_of_them_is_invalid() {
    let args = ServeArgs {
        health_probe_timeout: some("soon"),
        http_request_timeout: some("1s"),
        ..valid()
    };

    assert_eq!(variables(args), ["HEALTH_PROBE_TIMEOUT"]);
}

#[test]
fn every_problem_is_reported_in_one_run_in_the_order_of_the_table() {
    let args = ServeArgs {
        app_env: some("staging"),
        app_port: some("99999"),
        database: DatabaseArgs {
            url: some("mysql://user:hunter2@h/db"),
            ..DatabaseArgs::default()
        },
        valkey: ValkeyArgs {
            url: some("http://valkey"),
            ..ValkeyArgs::default()
        },
        kafka: KafkaArgs {
            security_protocol: some("carrier-pigeon"),
            ..KafkaArgs::default()
        },
        ..ServeArgs::default()
    };

    let errors = Config::from_args(args).unwrap_err();

    assert_eq!(
        errors
            .problems()
            .iter()
            .map(|problem| problem.variable)
            .collect::<Vec<_>>(),
        [
            "APP_ENV",
            "APP_PORT",
            "DATABASE_URL",
            "VALKEY_URL",
            "KAFKA_SECURITY_PROTOCOL"
        ]
    );
    assert_eq!(
        errors.to_string(),
        "the configuration is invalid (5 problem(s))"
    );
    assert!(
        errors
            .problems()
            .iter()
            .all(|problem| !problem.reason.contains("hunter2"))
    );
}

type Mutator = fn(&mut ServeArgs);

/// One row per variable of `ServeArgs`: the variable, a way to make it the only problem, and the
/// variable that the problem names.
const FIELDS: [(&str, Mutator, &str); 22] = [
    ("APP_ENV", |a| a.app_env = some("x"), "APP_ENV"),
    ("APP_HOST", |a| a.app_host = some("x"), "APP_HOST"),
    ("APP_PORT", |a| a.app_port = some("x"), "APP_PORT"),
    (
        "APP_MANAGEMENT_PORT",
        |a| a.app_management_port = some("x"),
        "APP_MANAGEMENT_PORT",
    ),
    ("LOG_LEVEL", |a| a.log_level = some("x=y"), "LOG_LEVEL"),
    ("DATABASE_URL", |a| a.database.url = None, "DATABASE_URL"),
    (
        "DATABASE_MAX_CONNECTIONS",
        |a| a.database.max_connections = some("x"),
        "DATABASE_MAX_CONNECTIONS",
    ),
    (
        "DATABASE_MIN_CONNECTIONS",
        |a| a.database.min_connections = some("x"),
        "DATABASE_MIN_CONNECTIONS",
    ),
    (
        "DATABASE_STATEMENT_CACHE_CAPACITY",
        |a| a.database.statement_cache_capacity = some("x"),
        "DATABASE_STATEMENT_CACHE_CAPACITY",
    ),
    (
        "DATABASE_POOLED",
        |a| a.database.pooled = some("x"),
        "DATABASE_POOLED",
    ),
    (
        "DATABASE_LOCK_TIMEOUT",
        |a| a.database.lock_timeout = some("x"),
        "DATABASE_LOCK_TIMEOUT",
    ),
    (
        "DATABASE_IDLE_IN_TRANSACTION_TIMEOUT",
        |a| a.database.idle_in_transaction_timeout = some("x"),
        "DATABASE_IDLE_IN_TRANSACTION_TIMEOUT",
    ),
    (
        "DATABASE_IDLE_TIMEOUT",
        |a| a.database.idle_timeout = some("x"),
        "DATABASE_IDLE_TIMEOUT",
    ),
    (
        "DATABASE_MAX_LIFETIME",
        |a| a.database.max_lifetime = some("x"),
        "DATABASE_MAX_LIFETIME",
    ),
    (
        "DATABASE_TEST_BEFORE_ACQUIRE",
        |a| a.database.test_before_acquire = some("x"),
        "DATABASE_TEST_BEFORE_ACQUIRE",
    ),
    (
        "DATABASE_ACQUIRE_TIMEOUT",
        |a| a.database.acquire_timeout = some("x"),
        "DATABASE_ACQUIRE_TIMEOUT",
    ),
    (
        "DATABASE_STATEMENT_TIMEOUT",
        |a| a.database.statement_timeout = some("x"),
        "DATABASE_STATEMENT_TIMEOUT",
    ),
    (
        "HEALTH_PROBE_TIMEOUT",
        |a| a.health_probe_timeout = some("x"),
        "HEALTH_PROBE_TIMEOUT",
    ),
    (
        "HTTP_REQUEST_TIMEOUT",
        |a| a.http_request_timeout = some("x"),
        "HTTP_REQUEST_TIMEOUT",
    ),
    (
        "HTTP_HEADER_READ_TIMEOUT",
        |a| a.http_header_read_timeout = some("x"),
        "HTTP_HEADER_READ_TIMEOUT",
    ),
    (
        "HTTP_MAX_BODY_BYTES",
        |a| a.http_max_body_bytes = some("x"),
        "HTTP_MAX_BODY_BYTES",
    ),
    (
        "SHUTDOWN_GRACE_PERIOD",
        |a| a.shutdown_grace_period = some("x"),
        "SHUTDOWN_GRACE_PERIOD",
    ),
];

#[test]
fn every_field_of_serve_args_is_consumed_by_from_args() {
    use clap::{Args as _, Command};

    let declared: Vec<String> = ServeArgs::augment_args(Command::new("serve"))
        .get_arguments()
        .filter_map(|argument| argument.get_env())
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| catalogue::find(name).is_none())
        .collect();
    let mut tested: Vec<&str> = FIELDS.iter().map(|(variable, _, _)| *variable).collect();
    tested.sort_unstable();
    let mut declared: Vec<&str> = declared.iter().map(String::as_str).collect();
    declared.sort_unstable();
    assert_eq!(declared, tested);

    for (variable, mutate, reported) in FIELDS {
        let mut args = valid();
        mutate(&mut args);
        assert_eq!(variables(args), [reported], "{variable} is not consumed");
    }
}

/// The long flag of a variable, found through the arguments of `serve`.
fn flag_of(variable: &str) -> String {
    use clap::{Args as _, Command};

    ServeArgs::augment_args(Command::new("serve"))
        .get_arguments()
        .find(|argument| {
            argument
                .get_env()
                .is_some_and(|name| name.to_string_lossy() == variable)
        })
        .and_then(|argument| argument.get_long().map(str::to_owned))
        .unwrap_or_else(|| panic!("{variable} has no flag"))
}

/// The arguments of `serve` with the given variables set through their flags, on top of the
/// smallest production configuration.
fn with(extra: &[(&str, &str)]) -> ServeArgs {
    use clap::Parser as _;

    let mut values: std::collections::BTreeMap<&str, &str> = [
        ("APP_ENV", "prod"),
        ("LOG_LEVEL", "info"),
        ("DATABASE_URL", SECURE_DATABASE_URL),
        // The transports of production are encrypted, whatever the environment of the test run holds.
        ("VALKEY_URL", "rediss://valkey:6379/0"),
        ("VALKEY_LOCKOUT_URL", ""),
        ("SMTP_ENCRYPTION", "starttls"),
        ("KAFKA_SECURITY_PROTOCOL", "ssl"),
        ("KAFKA_SASL_MECHANISM", ""),
        ("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "0"),
        ("APP_SECRET", "a-production-application-secret-of-32-bytes"),
        ("FRONTEND_BASE_URL", "https://app.example.com"),
        ("OAUTH_ENCRYPTION_KEY", "a-production-oauth-encryption-key"),
        (
            "TWO_FACTOR_ENCRYPTION_KEY",
            "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=",
        ),
        // The development `.env` configures the local object store; the smallest production
        // configuration has none, whatever the environment of the test run holds.
        ("AVATAR_S3_ENDPOINT", R2_ENDPOINT),
        ("AVATAR_S3_BUCKET", ""),
        ("AVATAR_S3_ACCESS_KEY_ID", ""),
        ("AVATAR_S3_SECRET_ACCESS_KEY", ""),
        (
            "MAIL_PAYLOAD_ENCRYPTION_KEY",
            "a-production-mail-payload-key-of-32-bytes",
        ),
    ]
    .into_iter()
    .collect();
    values.extend(extra.iter().copied());
    let mut arguments = vec!["service".to_owned(), "serve".to_owned()];
    for (variable, value) in values {
        arguments.push(format!("--{}", flag_of(variable)));
        arguments.push(value.to_owned());
    }
    let crate::cli::Command::Serve(args) =
        crate::cli::Cli::try_parse_from(arguments).unwrap().command
    else {
        panic!("`serve` expected");
    };
    args
}

fn config_with(extra: &[(&str, &str)]) -> Config {
    Config::from_args(with(extra)).unwrap()
}

fn problems_with(extra: &[(&str, &str)]) -> Vec<(&'static str, String)> {
    problems(with(extra))
}

#[test]
fn the_defaults_of_every_group_are_the_documented_ones() {
    let config = Config::from_args(valid()).unwrap();

    assert_eq!(config.app.api_base_url, "https://localhost");
    assert_eq!(config.app.cors_allow_origin, "(?!)");
    // The production configuration of `valid()` sets the TLS URL; the default is the cleartext one.
    assert_eq!(config.valkey.url, "rediss://valkey:6379/0");
    assert_eq!(config.valkey.lockout_url(), "rediss://valkey:6379/0");
    assert_eq!(config.valkey.command_timeout, Duration::from_millis(250));
    assert_eq!(config.valkey.user_cache_ttl, Duration::from_secs(600));
    assert_eq!(config.auth.jwt_issuer, "vilnacrm-user-service");
    assert_eq!(config.auth.jwt_token_ttl, Duration::from_secs(3600));
    assert_eq!(config.auth.lockout_max_attempts, 20);
    assert_eq!(config.auth.lockout_account_max_attempts, 100);
    assert_eq!(
        config.auth.password_legacy_timing_floor,
        Duration::from_millis(2_500)
    );
    assert_eq!(config.auth.two_factor_lockout_max_attempts, 10);
    assert_eq!(
        config.auth.two_factor_lockout_duration,
        Duration::from_mins(15)
    );
    assert_eq!(
        config.kafka.unconfirmed_account_ttl,
        Duration::from_hours(720)
    );
    assert_eq!(config.auth.password_hash_memory_kib, 19_456);
    assert_eq!(config.auth.password_hash_iterations, 2);
    assert_eq!(config.auth.password_hash_parallelism, 1);
    assert_eq!(config.auth.password_hash_max_waiters, 0);
    assert!(!config.auth.oauth_enable_implicit_grant);
    assert!(!config.auth.oauth_authorize_implicit_consent);
    assert!(config.auth.oauth_persist_access_token);
    assert_eq!(config.tokens.access_token_ttl, Duration::from_secs(3600));
    assert_eq!(config.tokens.auth_code_ttl, Duration::from_secs(600));
    assert_eq!(
        config.tokens.refresh_token_ttl,
        Duration::from_hours(30 * 24)
    );
    assert_eq!(config.tokens.confirmation_token_length, 32);
    assert_eq!(
        config.tokens.password_reset_token_lifetime,
        Duration::from_secs(3600)
    );
    assert_eq!(config.passkey.rp_id, "localhost");
    assert_eq!(config.passkey.allowed_origins.len(), 3);
    assert!(!config.passkey.production_traffic_enabled);
    assert_eq!(config.avatars.storage_driver, "s3");
    assert_eq!(config.avatars.s3_endpoint.as_deref(), Some(R2_ENDPOINT));
    assert_eq!(config.avatars.max_bytes, 2_097_152);
    assert_eq!(config.mail.smtp_port, 1025);
    assert_eq!(config.mail.smtp_encryption, "starttls");
    assert_eq!(config.kafka.bootstrap_servers, "kafka:9092");
    assert_eq!(config.kafka.delivery_timeout, Duration::from_secs(5));
    assert!(!config.kafka.account_notifications_enabled);
    assert_eq!(config.flags.ofrep_url, None);
    assert_eq!(config.flags.timeout, Duration::from_millis(200));
    assert_eq!(config.gateway.client_ip_header, "x-forwarded-for");
    assert_eq!(config.gateway.trusted_cidrs.len(), 1);
    assert_eq!(config.limits.user_batch_max_size, 100);
    assert_eq!(config.limits.user_insert_batch_size, 5000);
}

#[test]
fn the_social_redirect_uris_default_to_the_callbacks_of_the_public_base_url() {
    let config = config_with(&[
        ("API_BASE_URL", "https://api.example.com/"),
        (
            "OAUTH_GITHUB_REDIRECT_URI",
            "https://elsewhere.example.com/cb",
        ),
    ]);

    assert_eq!(
        config.social.github_redirect_uri,
        "https://elsewhere.example.com/cb"
    );
    assert_eq!(
        config.social.google_redirect_uri,
        "https://api.example.com/api/auth/social/google/callback"
    );
    assert_eq!(
        config.social.facebook_redirect_uri,
        "https://api.example.com/api/auth/social/facebook/callback"
    );
    assert_eq!(
        config.social.twitter_redirect_uri,
        "https://api.example.com/api/auth/social/twitter/callback"
    );
}

#[test]
fn every_group_accepts_valid_values() {
    let config = config_with(&[
        // The development environment: it accepts the cleartext values below.
        ("APP_ENV", "dev"),
        ("API_BASE_URL", "https://api.example.com"),
        ("CORS_ALLOW_ORIGIN", "^https://app.example.com$"),
        ("VALKEY_URL", "rediss://cache:6380/1"),
        ("VALKEY_LOCKOUT_URL", "redis://lockout:6379/2"),
        ("VALKEY_COMMAND_TIMEOUT", "100ms"),
        ("USER_CACHE_TTL_SECONDS", "60"),
        ("JWT_ISSUER", "issuer"),
        ("AUTH_ACCESS_TOKEN_TTL_SECONDS", "120"),
        ("SIGNIN_LOCKOUT_MAX_ATTEMPTS", "5"),
        ("SIGNIN_LOCKOUT_ACCOUNT_MAX_ATTEMPTS", "50"),
        ("PASSWORD_LEGACY_TIMING_FLOOR_MS", "0"),
        ("TWO_FACTOR_LOCKOUT_MAX_ATTEMPTS", "4"),
        ("TWO_FACTOR_LOCKOUT_SECONDS", "120"),
        ("UNCONFIRMED_ACCOUNT_TTL", "86400"),
        ("PASSWORD_HASH_MEMORY_KIB", "8"),
        ("PASSWORD_HASH_ITERATIONS", "1"),
        ("PASSWORD_HASH_PARALLELISM", "2"),
        ("PASSWORD_HASH_MAX_WAITERS", "7"),
        ("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "1"),
        ("OAUTH_ENABLE_IMPLICIT_GRANT", "1"),
        ("OAUTH_PERSIST_ACCESS_TOKEN", "false"),
        ("ACCESS_TOKEN_TTL", "PT2H"),
        ("REFRESH_TOKEN_TTL", "P2W"),
        ("PASSWORD_RESET_TOKEN_EXPIRATION_HOURS", "2"),
        (
            "PASSKEY_ALLOWED_ORIGINS",
            "https://a.example.com, https://b.example.com",
        ),
        ("PASSKEY_PRODUCTION_TRAFFIC_ENABLED", "true"),
        ("AVATAR_STORAGE_DRIVER", "local"),
        ("AVATAR_S3_ENDPOINT", "http://minio:9000"),
        ("AVATAR_MAX_BYTES", "1024"),
        ("SMTP_PORT", "587"),
        ("SMTP_ENCRYPTION", "starttls"),
        ("SMTP_TIMEOUT", "2s"),
        ("KAFKA_DELIVERY_TIMEOUT_MS", "1500"),
        ("ACCOUNT_NOTIFICATIONS_ENABLED", "true"),
        ("FEATURE_FLAGS_OFREP_URL", "http://flags:8016"),
        ("FEATURE_FLAGS_TIMEOUT", "50ms"),
        ("GATEWAY_CLIENT_IP_HEADER", "x-real-ip"),
        ("GATEWAY_TRUSTED_CIDRS", "10.0.0.0/8, ::1/128"),
        ("USER_BATCH_MAX_SIZE", "10"),
        ("PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS", "7"),
        ("PASSWORD_RESET_RATE_LIMIT_INTERVAL", "2 minutes"),
    ]);

    assert_eq!(config.valkey.url, "rediss://cache:6380/1");
    assert_eq!(config.valkey.lockout_url(), "redis://lockout:6379/2");
    assert_eq!(config.valkey.command_timeout, Duration::from_millis(100));
    assert_eq!(config.auth.lockout_max_attempts, 5);
    assert_eq!(config.auth.lockout_account_max_attempts, 50);
    assert_eq!(config.auth.password_legacy_timing_floor, Duration::ZERO);
    assert_eq!(config.auth.two_factor_lockout_max_attempts, 4);
    assert_eq!(
        config.auth.two_factor_lockout_duration,
        Duration::from_secs(120)
    );
    assert_eq!(
        config.kafka.unconfirmed_account_ttl,
        Duration::from_hours(24)
    );
    assert_eq!(config.auth.password_hash_memory_kib, 8);
    assert_eq!(config.auth.password_hash_iterations, 1);
    assert_eq!(config.auth.password_hash_parallelism, 2);
    assert_eq!(config.auth.password_hash_max_waiters, 7);
    assert!(config.auth.oauth_enable_implicit_grant);
    assert!(config.auth.oauth_authorize_implicit_consent);
    assert!(!config.auth.oauth_persist_access_token);
    assert_eq!(config.tokens.access_token_ttl, Duration::from_secs(7200));
    assert_eq!(
        config.tokens.password_reset_token_lifetime,
        Duration::from_secs(7200)
    );
    assert_eq!(config.passkey.allowed_origins.len(), 2);
    assert!(config.passkey.production_traffic_enabled);
    assert_eq!(config.avatars.storage_driver, "local");
    assert_eq!(
        config.avatars.s3_endpoint.as_deref(),
        Some("http://minio:9000")
    );
    assert_eq!(config.mail.smtp_port, 587);
    assert_eq!(config.kafka.delivery_timeout, Duration::from_millis(1500));
    assert!(config.kafka.account_notifications_enabled);
    assert_eq!(config.flags.ofrep_url.as_deref(), Some("http://flags:8016"));
    assert_eq!(config.gateway.client_ip_header, "x-real-ip");
    assert_eq!(config.gateway.trusted_cidrs.len(), 2);
    assert_eq!(config.limits.user_batch_max_size, 10);
    let limit = config.rate_limits.get("password_reset").unwrap();
    assert_eq!(limit.max_requests, 7);
    assert_eq!(limit.interval, Duration::from_secs(120));
    assert_eq!(config.rate_limits.get("no_such_limiter"), None);
}

#[test]
fn every_limiter_has_a_limit_by_default() {
    let config = Config::from_args(valid()).unwrap();

    for name in LIMITER_NAMES {
        assert!(config.rate_limits.get(name).is_some(), "{name}");
    }
    assert_eq!(config.rate_limits.0.len(), LIMITER_NAMES.len());
}

#[rstest]
#[case("PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS", "0")]
#[case("PASSWORD_RESET_RATE_LIMIT_INTERVAL", "soon")]
#[case("VALKEY_URL", "http://cache:6379")]
#[case("JWT_TOKEN_TTL", "0")]
#[case("PASSWORD_HASH_MEMORY_KIB", "7")]
#[case("PASSWORD_HASH_MEMORY_KIB", "fast")]
#[case("PASSWORD_HASH_ITERATIONS", "0")]
#[case("PASSWORD_HASH_PARALLELISM", "17")]
#[case("PASSWORD_HASH_MAX_WAITERS", "many")]
#[case("SMTP_ENCRYPTION", "ssl")]
#[case("AVATAR_STORAGE_DRIVER", "ftp")]
#[case("GATEWAY_TRUSTED_CIDRS", "10.0.0.0/33")]
#[case("GATEWAY_CLIENT_IP_HEADER", "not a header")]
#[case("ACCESS_TOKEN_TTL", "1 hour")]
#[case("CONFIRMATION_TOKEN_LENGTH", "8")]
#[case("PASSKEY_ALLOWED_ORIGINS", "https://a.example.com/path")]
#[case("KAFKA_DELIVERY_TIMEOUT_MS", "0")]
#[case("FEATURE_FLAGS_OFREP_URL", "ftp://flags")]
#[case("API_BASE_URL", "localhost")]
fn an_invalid_value_names_its_variable_and_is_never_echoed(
    #[case] variable: &str,
    #[case] value: &str,
) {
    let found = problems_with(&[(variable, value)]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, variable);
    assert!(!found[0].1.contains(value) || value.len() < 4, "{found:?}");
}

#[test]
fn production_refuses_an_empty_or_development_secret() {
    for variable in [
        "APP_SECRET",
        "OAUTH_ENCRYPTION_KEY",
        "TWO_FACTOR_ENCRYPTION_KEY",
        "MAIL_PAYLOAD_ENCRYPTION_KEY",
    ] {
        for value in [
            "",
            "   ",
            "local-dev-only",
            "2e222659c5b006df8d0e68cc33913706",
        ] {
            let found = problems_with(&[(variable, value)]);

            assert_eq!(
                found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
                [variable],
                "{variable}={value:?}"
            );
        }
    }
}

#[rstest]
#[case("SMTP_USERNAME", "mailer", "SMTP_PASSWORD")]
#[case("KAFKA_SASL_MECHANISM", "PLAIN", "KAFKA_SASL_PASSWORD")]
#[case("AVATAR_S3_ACCESS_KEY_ID", "key", "AVATAR_S3_SECRET_ACCESS_KEY")]
#[case("OAUTH_GITHUB_CLIENT_ID", "id", "OAUTH_GITHUB_CLIENT_SECRET")]
#[case("OAUTH_GOOGLE_CLIENT_ID", "id", "OAUTH_GOOGLE_CLIENT_SECRET")]
#[case("OAUTH_FACEBOOK_CLIENT_ID", "id", "OAUTH_FACEBOOK_CLIENT_SECRET")]
#[case("OAUTH_TWITTER_CLIENT_ID", "id", "OAUTH_TWITTER_CLIENT_SECRET")]
fn an_integration_that_is_switched_on_needs_its_secret_in_production(
    #[case] switch: &str,
    #[case] value: &str,
    #[case] secret: &str,
) {
    let found = problems_with(&[(switch, value)]);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        [secret]
    );
    let accepted = config_with(&[(switch, value), (secret, "a-production-secret-value")]);
    assert_eq!(accepted.app_env, AppEnv::Prod);
}

#[test]
fn production_refuses_the_s3_driver_without_an_endpoint() {
    for endpoint in ["", "   "] {
        let found = problems_with(&[("AVATAR_S3_ENDPOINT", endpoint)]);

        assert_eq!(
            found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            ["AVATAR_S3_ENDPOINT"],
            "{endpoint:?}"
        );
        assert!(found[0].1.contains("required in prod"), "{found:?}");
    }
}

#[test]
fn production_accepts_the_s3_driver_with_an_endpoint_and_the_local_driver_without_one() {
    let with_endpoint = config_with(&[]);
    assert_eq!(
        with_endpoint.avatars.s3_endpoint.as_deref(),
        Some(R2_ENDPOINT)
    );

    let local = config_with(&[
        ("AVATAR_STORAGE_DRIVER", "local"),
        ("AVATAR_S3_ENDPOINT", ""),
    ]);
    assert_eq!(local.avatars.storage_driver, "local");
}

#[test]
fn development_and_test_allow_the_s3_driver_without_an_endpoint() {
    for app_env in ["dev", "test"] {
        let config = config_with(&[("APP_ENV", app_env), ("AVATAR_S3_ENDPOINT", "")]);

        assert_eq!(config.avatars.s3_endpoint, None, "{app_env}");
    }
}

#[test]
fn development_and_test_do_not_require_secrets() {
    for app_env in ["dev", "test"] {
        let config = Config::from_args(ServeArgs {
            app_env: some(app_env),
            database: DatabaseArgs {
                url: some("postgres://app:secret@localhost:5432/app"),
                ..DatabaseArgs::default()
            },
            ..ServeArgs::default()
        })
        .unwrap();

        assert_eq!(config.app.frontend_base_url, DEVELOPMENT_FRONTEND_BASE_URL);
    }
}

#[rstest]
#[case("")]
#[case("http://app.example.com")]
#[case("https://app.example.com/app")]
#[case("app.example.com")]
fn production_refuses_a_frontend_that_is_not_an_https_origin(#[case] value: &str) {
    let found = problems_with(&[("FRONTEND_BASE_URL", value)]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "FRONTEND_BASE_URL");
}

#[test]
fn development_allows_an_http_frontend_but_not_a_path() {
    let accepted = |value: &str| {
        let mut args = with(&[("FRONTEND_BASE_URL", value)]);
        args.app_env = some("dev");
        Config::from_args(args)
    };

    assert_eq!(
        accepted("http://localhost:3000")
            .unwrap()
            .app
            .frontend_base_url,
        "http://localhost:3000"
    );
    let rejected = accepted("http://localhost:3000/app").unwrap_err();
    assert_eq!(rejected.problems()[0].variable, "FRONTEND_BASE_URL");
    assert!(rejected.problems()[0].reason.contains("http or https"));
}

#[test]
fn production_refuses_a_development_database_password() {
    for password in DEVELOPMENT_SECRETS {
        let url = format!("postgres://app:{password}@localhost:5432/app?sslmode=require");
        let found = problems_with(&[("DATABASE_URL", &url)]);

        assert_eq!(found.len(), 1, "{password}");
        assert_eq!(found[0].0, "DATABASE_URL");
        assert!(!found[0].1.contains(password));
    }
}

#[rstest]
#[case("APP_SECRET")]
#[case("OAUTH_ENCRYPTION_KEY")]
#[case("MAIL_PAYLOAD_ENCRYPTION_KEY")]
fn production_refuses_a_development_value_with_white_space_around_it(#[case] variable: &str) {
    let found = problems_with(&[(variable, " local-dev-only-app-secret\n")]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, variable);
    assert!(found[0].1.contains("development value"), "{found:?}");
}

#[test]
fn production_refuses_a_stand_in_for_the_social_providers() {
    let found = problems_with(&[("OAUTH_PROVIDER_BASE_URL", "http://provider-stub:8080")]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "OAUTH_PROVIDER_BASE_URL");
    assert!(found[0].1.contains("empty in prod"));
}

#[test]
fn a_stand_in_for_the_social_providers_is_accepted_outside_production() {
    let url = "http://provider-stub:8080";
    assert_eq!(
        config_with(&[("APP_ENV", "test"), ("OAUTH_PROVIDER_BASE_URL", url)])
            .social
            .provider_base_url
            .as_deref(),
        Some(url)
    );
    assert_eq!(config_with(&[]).social.provider_base_url, None);
}

#[test]
fn the_secrets_never_appear_in_a_debug_rendering() {
    let config = config_with(&[]);

    let rendered = format!("{config:?}");

    assert!(!rendered.contains("a-production-application-secret-of-32-bytes"));
    assert!(!rendered.contains("a-production-oauth-encryption-key"));
}

#[test]
fn every_variable_of_the_catalogue_is_bound_to_a_flag_and_a_field() {
    let args = with(&[
        ("VALKEY_URL", "redis://cache:6379/0"),
        ("USER_BATCH_MAX_SIZE", "7"),
    ]);

    for variable in GROUPS.iter().flat_map(|group| group.iter()) {
        assert_eq!(
            flag_of(variable.name),
            variable.name.to_lowercase().replace('_', "-"),
            "{}",
            variable.name
        );
    }
    assert_eq!(args.valkey.raw("VALKEY_URL"), Some("redis://cache:6379/0"));
    assert_eq!(args.limits.raw("USER_BATCH_MAX_SIZE"), Some("7"));
    assert_eq!(
        args.app.raw("APP_SECRET"),
        Some("a-production-application-secret-of-32-bytes")
    );
    for variable in RATE_LIMITS {
        assert_eq!(
            args.rate_limits.raw(variable.name),
            None,
            "{}",
            variable.name
        );
    }
    for raw in [
        args.app.raw("NOT_A_VARIABLE"),
        args.valkey.raw("NOT_A_VARIABLE"),
        args.auth.raw("NOT_A_VARIABLE"),
        args.tokens.raw("NOT_A_VARIABLE"),
        args.social.raw("NOT_A_VARIABLE"),
        args.passkey.raw("NOT_A_VARIABLE"),
        args.avatars.raw("NOT_A_VARIABLE"),
        args.mail.raw("NOT_A_VARIABLE"),
        args.kafka.raw("NOT_A_VARIABLE"),
        args.flags.raw("NOT_A_VARIABLE"),
        args.limits.raw("NOT_A_VARIABLE"),
        args.gateway.raw("NOT_A_VARIABLE"),
        args.rate_limits.raw("NOT_A_VARIABLE"),
    ] {
        assert_eq!(raw, None);
    }
}

#[test]
fn every_variable_of_the_catalogue_is_documented() {
    let documentation = include_str!("../../../../docs/environment.md");

    for variable in GROUPS.iter().flat_map(|group| group.iter()) {
        assert!(
            documentation.contains(&format!("`{}`", variable.name)),
            "{} is not in docs/environment.md",
            variable.name
        );
    }
}

#[test]
fn the_catalogue_names_are_in_the_environment_files_only_with_development_secrets() {
    for file in [
        include_str!("../../../../.env"),
        include_str!("../../../../.env.test"),
    ] {
        for line in file.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let secret = [
                "APP_SECRET",
                "OAUTH_ENCRYPTION_KEY",
                "TWO_FACTOR_ENCRYPTION_KEY",
                "MAIL_PAYLOAD_ENCRYPTION_KEY",
            ]
            .contains(&name);
            if secret {
                assert!(
                    DEVELOPMENT_SECRETS.contains(&value),
                    "{name} must be a development value"
                );
            }
        }
    }
}

fn migrate_args(url: Option<&str>, migration_url: Option<&str>) -> MigrateArgs {
    MigrateArgs {
        app_env: some("dev"),
        database: DatabaseArgs {
            url: url.map(str::to_owned),
            ..DatabaseArgs::default()
        },
        migration_url: migration_url.map(str::to_owned),
        wait_timeout: None,
        action: None,
    }
}

fn migrate_problems(args: &MigrateArgs) -> Vec<(&'static str, String)> {
    MigrateSettings::from_args(args)
        .unwrap_err()
        .problems()
        .iter()
        .map(|problem| (problem.variable, problem.reason.clone()))
        .collect()
}

#[test]
fn migrate_uses_the_migration_url_and_does_not_need_the_database_url() {
    let args = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));

    let settings = MigrateSettings::from_args(&args).unwrap();

    assert_eq!(
        settings.database.url,
        "postgres://owner:pw@database:5432/app"
    );
}

#[test]
fn the_migration_url_wins_over_the_database_url() {
    let args = migrate_args(
        Some("postgres://app:pw@pooler:6432/app"),
        Some("postgres://owner:pw@database:5432/app"),
    );

    let settings = MigrateSettings::from_args(&args).unwrap();

    assert_eq!(
        settings.database.url,
        "postgres://owner:pw@database:5432/app"
    );
}

#[test]
fn migrate_refuses_a_migration_url_whose_host_is_the_pooler() {
    let args = migrate_args(None, Some("postgres://owner:pw@pooler:6432/app"));

    let found = migrate_problems(&args);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_MIGRATION_URL");
    assert!(found[0].1.contains("pooler"));
}

#[test]
fn migrate_refuses_a_database_url_whose_host_is_the_pooler() {
    let args = migrate_args(Some("postgres://app:pw@pgbouncer:6432/app"), None);

    let found = migrate_problems(&args);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_URL");
}

#[test]
fn migrate_accepts_a_statement_cache_of_zero_over_the_direct_url() {
    let mut args = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));
    args.database.statement_cache_capacity = some("0");

    let settings = MigrateSettings::from_args(&args).unwrap();

    assert_eq!(settings.database.statement_cache_capacity, 0);
}

#[test]
fn migrate_names_the_migration_url_when_it_is_malformed_or_missing() {
    let malformed = migrate_problems(&migrate_args(None, Some("mysql://x")));
    let missing = migrate_problems(&migrate_args(None, None));

    assert_eq!(malformed[0].0, "DATABASE_MIGRATION_URL");
    assert_eq!(missing, [("DATABASE_URL", "is required".to_owned())]);
}

#[test]
fn migrate_keeps_the_name_of_a_problem_that_is_not_the_url() {
    let mut args = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));
    args.database.acquire_timeout = Some("soon".to_owned());

    let found = migrate_problems(&args);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_ACQUIRE_TIMEOUT");
}

#[test]
fn a_worker_whose_sasl_protocol_has_no_mechanism_names_the_variable() {
    let args = WorkerArgs {
        app_env: some("dev"),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@database:5432/app".to_owned()),
            ..DatabaseArgs::default()
        },
        kafka: KafkaArgs {
            security_protocol: Some("sasl_ssl".to_owned()),
            ..KafkaArgs::default()
        },
        ..WorkerArgs::default()
    };

    let errors = WorkerSettings::from_args(&args).err().unwrap();

    assert_eq!(errors.problems().len(), 1);
    assert_eq!(errors.problems()[0].variable, "KAFKA_SASL_MECHANISM");
}

fn worker_with(management: ManagementArgs) -> WorkerArgs {
    WorkerArgs {
        app_env: some("dev"),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@database:5432/app".to_owned()),
            ..DatabaseArgs::default()
        },
        management,
        ..WorkerArgs::default()
    }
}

#[test]
fn a_worker_serves_its_metrics_on_all_addresses_at_9090_by_default() {
    let settings = WorkerSettings::from_args(&worker_with(ManagementArgs::default())).unwrap();

    assert_eq!(settings.management.host.to_string(), "0.0.0.0");
    assert_eq!(settings.management.port, 9090);
}

#[test]
fn a_worker_takes_the_management_address_of_the_service_variables() {
    let management = ManagementArgs {
        app_host: Some("127.0.0.1".to_owned()),
        app_management_port: Some("9191".to_owned()),
    };

    let settings = WorkerSettings::from_args(&worker_with(management)).unwrap();

    assert_eq!(settings.management.host.to_string(), "127.0.0.1");
    assert_eq!(settings.management.port, 9191);
}

#[test]
fn a_worker_names_an_invalid_management_variable() {
    let management = ManagementArgs {
        app_host: Some("not-an-ip".to_owned()),
        app_management_port: Some("99999".to_owned()),
    };

    let errors = WorkerSettings::from_args(&worker_with(management))
        .err()
        .unwrap();

    let named: Vec<&str> = errors.problems().iter().map(|p| p.variable).collect();
    assert_eq!(named, ["APP_HOST", "APP_MANAGEMENT_PORT"]);
}

#[test]
fn a_command_that_reads_only_the_database_gets_its_settings_or_the_problems() {
    let settings = database_settings(&DatabaseArgs {
        url: Some("postgres://app:pw@localhost:5432/app".to_owned()),
        max_connections: Some("7".to_owned()),
        acquire_timeout: Some("3s".to_owned()),
        statement_timeout: Some("9s".to_owned()),
        ..DatabaseArgs::default()
    })
    .unwrap();

    assert_eq!(settings.url, "postgres://app:pw@localhost:5432/app");
    assert_eq!(settings.max_connections, 7);
    assert_eq!(settings.acquire_timeout, Duration::from_secs(3));
    assert_eq!(settings.statement_timeout, Duration::from_secs(9));
    let errors = database_settings(&DatabaseArgs::default()).unwrap_err();
    assert_eq!(errors.0.len(), 1);
    assert_eq!(errors.0[0].variable, "DATABASE_URL");
}

#[rstest]
#[case("APP_SECRET")]
#[case("OAUTH_ENCRYPTION_KEY")]
#[case("MAIL_PAYLOAD_ENCRYPTION_KEY")]
fn production_refuses_a_key_of_fewer_than_32_bytes(#[case] variable: &str) {
    let short = "x".repeat(31);

    let found = problems_with(&[(variable, &short)]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, variable);
    assert!(found[0].1.contains("at least 32 bytes"));
    assert!(!found[0].1.contains(&short));
    config_with(&[(variable, &"x".repeat(32))]);
}

#[rstest]
#[case("APP_SECRET")]
#[case("OAUTH_ENCRYPTION_KEY")]
#[case("MAIL_PAYLOAD_ENCRYPTION_KEY")]
fn production_does_not_count_the_white_space_around_a_key(#[case] variable: &str) {
    let padded = format!("  {}\n", "x".repeat(31));

    let found = problems_with(&[(variable, &padded)]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, variable);
    assert!(found[0].1.contains("at least 32 bytes"));
}

#[test]
fn production_accepts_a_short_credential_that_is_issued_elsewhere() {
    config_with(&[
        ("SMTP_USERNAME", "mailer"),
        ("SMTP_PASSWORD", "x1"),
        ("OAUTH_GITHUB_CLIENT_ID", "id"),
        ("OAUTH_GITHUB_CLIENT_SECRET", "x2"),
        ("AVATAR_S3_ACCESS_KEY_ID", "id"),
        ("AVATAR_S3_SECRET_ACCESS_KEY", "x3"),
    ]);
}

#[rstest]
#[case("not base64 at all, but long enough to pass a length rule")]
#[case("YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFh")]
#[case("YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFh")]
fn production_refuses_a_two_factor_key_that_is_not_32_bytes_in_base64(#[case] value: &str) {
    let found = problems_with(&[("TWO_FACTOR_ENCRYPTION_KEY", value)]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "TWO_FACTOR_ENCRYPTION_KEY");
    assert!(found[0].1.contains("32 bytes in base64"));
}

#[test]
fn development_accepts_short_keys() {
    let mut args = with(&[
        ("APP_SECRET", "short"),
        ("MAIL_PAYLOAD_ENCRYPTION_KEY", "short"),
    ]);
    args.app_env = some("dev");

    assert!(Config::from_args(args).is_ok());
}

fn fixture_path(name: &str) -> String {
    format!(
        "{}/../../tests/support/fixtures/jwt/{name}.pem",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn the_fingerprints_are_those_of_the_committed_fixture_keys() {
    for name in ["private", "public", "other-private"] {
        let pem = std::fs::read(fixture_path(name)).unwrap();

        assert!(
            rules::FIXTURE_KEY_FINGERPRINTS.contains(&rules::fingerprint(&pem).as_str()),
            "{name}"
        );
    }
}

#[rstest]
#[case("JWT_PRIVATE_KEY_FILE", "private")]
#[case("JWT_PUBLIC_KEY_FILE", "public")]
#[case("OAUTH_PRIVATE_KEY_FILE", "other-private")]
#[case("OAUTH_PUBLIC_KEY_FILE", "public")]
fn production_refuses_a_committed_fixture_key(#[case] variable: &str, #[case] name: &str) {
    let found = problems_with(&[(variable, &fixture_path(name))]);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, variable);
}

#[test]
fn production_refuses_a_fixture_key_with_other_trailing_white_space() {
    let mut pem = std::fs::read(fixture_path("private")).unwrap();
    pem.extend_from_slice(b"\r\n\r\n");
    let copy = std::env::temp_dir().join(format!("fixture-copy-{}.pem", std::process::id()));
    std::fs::write(&copy, pem).unwrap();

    let found = problems_with(&[("JWT_PRIVATE_KEY_FILE", copy.to_str().unwrap())]);
    std::fs::remove_file(&copy).unwrap();

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "JWT_PRIVATE_KEY_FILE");
}

#[test]
fn production_accepts_a_key_file_that_is_missing_or_not_a_fixture() {
    let other = std::env::temp_dir().join(format!("other-key-{}.pem", std::process::id()));
    std::fs::write(
        &other,
        b"-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n",
    )
    .unwrap();

    let config = config_with(&[
        ("JWT_PRIVATE_KEY_FILE", other.to_str().unwrap()),
        ("JWT_PUBLIC_KEY_FILE", "/nonexistent/public.pem"),
    ]);
    std::fs::remove_file(&other).unwrap();

    assert_eq!(config.app_env, AppEnv::Prod);
}

#[rstest]
#[case("dev")]
#[case("test")]
fn every_environment_refuses_two_jwt_files_that_are_not_one_pair(#[case] app_env: &str) {
    let mut args = with(&[
        ("JWT_PRIVATE_KEY_FILE", &fixture_path("other-private")),
        ("JWT_PUBLIC_KEY_FILE", &fixture_path("public")),
    ]);
    args.app_env = some(app_env);

    let errors = Config::from_args(args).unwrap_err();

    let variables: Vec<_> = errors.problems().iter().map(|one| one.variable).collect();
    assert_eq!(variables, ["JWT_PUBLIC_KEY_FILE"]);
}

#[rstest]
#[case("prod")]
#[case("test")]
fn every_environment_refuses_a_missing_authority_of_valkey(#[case] app_env: &str) {
    let mut args = with(&[
        ("VALKEY_URL", "rediss://cache:6379/0"),
        ("VALKEY_SSL_CA_FILE", "/nonexistent/ca.crt"),
    ]);
    args.app_env = some(app_env);

    let errors = Config::from_args(args).unwrap_err();

    let found = errors.problems();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].variable, "VALKEY_SSL_CA_FILE");
    assert!(!errors.to_string().contains("/nonexistent"), "{errors}");
}

#[test]
fn a_matching_jwt_pair_is_accepted() {
    let mut args = with(&[
        ("JWT_PRIVATE_KEY_FILE", &fixture_path("private")),
        ("JWT_PUBLIC_KEY_FILE", &fixture_path("public")),
    ]);
    args.app_env = some("test");

    assert!(Config::from_args(args).is_ok());
}

#[test]
fn the_accepted_key_changes_name_known_keys_only() {
    let accepted = config_with(&[("ACCEPTED_KEY_CHANGES", " jwt , oauth-encryption ")]);
    let found = problems_with(&[("ACCEPTED_KEY_CHANGES", "jwt,everything")]);

    assert_eq!(
        accepted.auth.accepted_key_changes,
        ["jwt", "oauth-encryption"]
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "ACCEPTED_KEY_CHANGES");
}

#[test]
fn development_accepts_the_fixture_keys() {
    let mut args = with(&[("JWT_PRIVATE_KEY_FILE", &fixture_path("private"))]);
    args.app_env = some("dev");

    assert!(Config::from_args(args).is_ok());
}

#[rstest]
#[case("https://app.example.com")]
#[case("^https://app\\.example\\.com")]
#[case("https://app\\.example\\.com$")]
#[case("^https://app\\.example\\.com\\$")]
#[case("^https://a\\.example\\.com$|https://evil\\.example")]
#[case("^https://a\\.example\\.com|https://b\\.example\\.com$")]
fn production_refuses_a_cors_pattern_that_is_not_anchored(#[case] pattern: &str) {
    let found = problems_with(&[("CORS_ALLOW_ORIGIN", pattern)]);

    assert_eq!(found.len(), 1, "{pattern:?}: {found:?}");
    assert_eq!(found[0].0, "CORS_ALLOW_ORIGIN");
}

#[rstest]
#[case("^https://app\\.vilnacrm\\.com$")]
#[case("^https://(app|admin)\\.vilnacrm\\.com$")]
#[case("^https://[a|b]\\.vilnacrm\\.com$")]
#[case("^https://app\\|x\\.vilnacrm\\.com$")]
#[case("(?!)")]
fn production_accepts_an_anchored_cors_pattern_and_the_default(#[case] pattern: &str) {
    assert_eq!(
        config_with(&[("CORS_ALLOW_ORIGIN", pattern)])
            .app
            .cors_allow_origin,
        pattern
    );
}

#[test]
fn development_accepts_a_cors_pattern_that_is_not_anchored() {
    let mut args = with(&[("CORS_ALLOW_ORIGIN", "localhost")]);
    args.app_env = some("dev");

    assert!(Config::from_args(args).is_ok());
}

fn prod_worker(database_url: &str) -> WorkerArgs {
    WorkerArgs {
        app_env: some("prod"),
        database: DatabaseArgs {
            url: some(database_url),
            ..DatabaseArgs::default()
        },
        kafka: KafkaArgs {
            security_protocol: some("ssl"),
            ..KafkaArgs::default()
        },
        ..WorkerArgs::default()
    }
}

fn worker_variables(args: &WorkerArgs) -> Vec<&'static str> {
    WorkerSettings::from_args(args)
        .err()
        .map_or_else(Vec::new, |errors| {
            errors.problems().iter().map(|p| p.variable).collect()
        })
}

#[test]
fn a_production_worker_refuses_a_development_database_password() {
    let args = prod_worker("postgres://app:local-dev-only@database:5432/app?sslmode=require");

    assert_eq!(worker_variables(&args), ["DATABASE_URL"]);
}

#[test]
fn a_production_worker_needs_the_secrets_of_the_integrations_it_switches_on() {
    let mut args =
        prod_worker("postgres://app:a-production-password@database:5432/app?sslmode=verify-full");
    args.kafka.sasl_mechanism = some("PLAIN");
    args.avatars.s3_access_key_id = some("key");

    assert_eq!(
        worker_variables(&args),
        ["KAFKA_SASL_PASSWORD", "AVATAR_S3_SECRET_ACCESS_KEY"]
    );
    args.kafka.sasl_password = some("a-production-kafka-password");
    args.avatars.s3_secret_access_key = some("a-production-s3-secret");
    assert!(WorkerSettings::from_args(&args).is_ok());
}

#[test]
fn a_worker_is_in_production_unless_the_environment_says_otherwise() {
    let mut args = prod_worker("postgres://app:local-dev-only@database:5432/app?sslmode=require");
    args.app_env = None;
    assert_eq!(worker_variables(&args), ["DATABASE_URL"]);

    for app_env in ["dev", "test"] {
        args.app_env = some(app_env);
        assert!(WorkerSettings::from_args(&args).is_ok(), "{app_env}");
    }
    args.app_env = some("staging");
    assert_eq!(worker_variables(&args), ["APP_ENV"]);
}

fn prod_mail_worker(key: &str) -> MailRelayArgs {
    MailRelayArgs {
        app_env: some("prod"),
        database: DatabaseArgs {
            url: some("postgres://app:a-production-password@database:5432/app?sslmode=require"),
            ..DatabaseArgs::default()
        },
        mail: MailArgs {
            payload_encryption_key: some(key),
            smtp_encryption: some("tls"),
            ..MailArgs::default()
        },
        ..MailRelayArgs::default()
    }
}

fn mail_worker_variables(args: &MailRelayArgs) -> Vec<&'static str> {
    MailWorkerSettings::from_args(args)
        .err()
        .map_or_else(Vec::new, |errors| {
            errors.problems().iter().map(|p| p.variable).collect()
        })
}

#[rstest]
#[case("local-dev-only-mail-payload-encryption-key")]
#[case("a-short-mail-payload-key")]
fn the_production_mail_worker_refuses_a_development_or_a_short_payload_key(#[case] key: &str) {
    assert_eq!(
        mail_worker_variables(&prod_mail_worker(key)),
        ["MAIL_PAYLOAD_ENCRYPTION_KEY"]
    );
}

#[test]
fn the_production_mail_worker_needs_its_smtp_password_and_accepts_a_strong_key() {
    let mut args = prod_mail_worker("a-production-mail-payload-key-of-32-bytes");
    assert!(MailWorkerSettings::from_args(&args).is_ok());

    args.mail.smtp_username = some("mailer");
    assert_eq!(mail_worker_variables(&args), ["SMTP_PASSWORD"]);
    args.app_env = some("dev");
    args.mail.payload_encryption_key = some("short");
    assert!(MailWorkerSettings::from_args(&args).is_ok());
}

#[rstest]
#[case("postgres://app:a-production-password@db:5432/app")]
#[case("postgres://app:a-production-password@db:5432/app?sslmode=disable")]
#[case("postgres://app:a-production-password@db:5432/app?sslmode=prefer")]
#[case("postgres://app:a-production-password@db:5432/app?sslmode=allow")]
fn production_refuses_a_database_url_without_tls(#[case] url: &str) {
    assert_eq!(
        problems_with(&[("DATABASE_URL", url)])
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        ["DATABASE_URL"]
    );
    let args = prod_worker(url);
    assert_eq!(worker_variables(&args), ["DATABASE_URL"]);
    let mut mail = prod_mail_worker("a-production-mail-payload-key-of-32-bytes");
    mail.database.url = some(url);
    assert_eq!(mail_worker_variables(&mail), ["DATABASE_URL"]);
}

#[rstest]
#[case("require")]
#[case("verify-ca")]
#[case("verify-full")]
fn production_accepts_a_database_url_with_tls(#[case] mode: &str) {
    let url = format!("postgres://app:a-production-password@db:5432/app?sslmode={mode}");

    assert!(Config::from_args(with(&[("DATABASE_URL", &url)])).is_ok());
    assert!(WorkerSettings::from_args(&prod_worker(&url)).is_ok());
}

#[test]
fn development_and_test_accept_a_database_url_without_tls() {
    for app_env in ["dev", "test"] {
        let url = "postgres://app:a-password@db:5432/app";
        let config = Config::from_args(with(&[("APP_ENV", app_env), ("DATABASE_URL", url)]));

        assert!(config.is_ok(), "{app_env}");
    }
}

#[test]
fn production_refuses_cleartext_smtp() {
    let found = problems_with(&[("SMTP_ENCRYPTION", "none")]);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["SMTP_ENCRYPTION"]
    );
    for mode in ["starttls", "tls"] {
        assert!(Config::from_args(with(&[("SMTP_ENCRYPTION", mode)])).is_ok());
    }
    let mut mail = prod_mail_worker("a-production-mail-payload-key-of-32-bytes");
    mail.mail.smtp_encryption = some("none");
    assert_eq!(mail_worker_variables(&mail), ["SMTP_ENCRYPTION"]);
}

#[rstest]
#[case("plaintext")]
#[case("sasl_plaintext")]
fn production_refuses_a_cleartext_kafka_protocol(#[case] protocol: &str) {
    let found = problems_with(&[
        ("KAFKA_SECURITY_PROTOCOL", protocol),
        ("KAFKA_SASL_MECHANISM", "PLAIN"),
        ("KAFKA_SASL_USERNAME", "service"),
        ("KAFKA_SASL_PASSWORD", "a-production-kafka-password"),
    ]);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["KAFKA_SECURITY_PROTOCOL"]
    );
    let mut args = prod_worker("postgres://app:a-production-password@db:5432/app?sslmode=require");
    args.kafka.security_protocol = some(protocol);
    args.kafka.sasl_mechanism = some("PLAIN");
    args.kafka.sasl_username = some("service");
    args.kafka.sasl_password = some("a-production-kafka-password");
    assert_eq!(worker_variables(&args), ["KAFKA_SECURITY_PROTOCOL"]);
}

#[test]
fn production_accepts_ssl_and_sasl_ssl_kafka_with_its_credentials() {
    assert!(Config::from_args(with(&[("KAFKA_SECURITY_PROTOCOL", "ssl")])).is_ok());
    let sasl = [
        ("KAFKA_SECURITY_PROTOCOL", "sasl_ssl"),
        ("KAFKA_SASL_MECHANISM", "SCRAM-SHA-512"),
        ("KAFKA_SASL_USERNAME", "service"),
        ("KAFKA_SASL_PASSWORD", "a-production-kafka-password"),
    ];
    assert!(Config::from_args(with(&sasl)).is_ok());
}

#[rstest]
#[case(&[], "KAFKA_SASL_MECHANISM")]
#[case(
    &[("KAFKA_SASL_MECHANISM", "PLAIN"), ("KAFKA_SASL_PASSWORD", "a-production-kafka-password")],
    "KAFKA_SASL_USERNAME"
)]
#[case(
    &[("KAFKA_SASL_MECHANISM", "PLAIN"), ("KAFKA_SASL_USERNAME", "service")],
    "KAFKA_SASL_PASSWORD"
)]
fn production_sasl_ssl_needs_the_mechanism_the_user_and_the_password(
    #[case] given: &[(&str, &str)],
    #[case] missing: &str,
) {
    let mut extra = vec![("KAFKA_SECURITY_PROTOCOL", "sasl_ssl")];
    extra.extend_from_slice(given);

    let found = problems_with(&extra);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        [missing]
    );
}

#[rstest]
#[case("VALKEY_URL", "redis://valkey:6379/0")]
#[case("VALKEY_LOCKOUT_URL", "redis://lockout:6379/0")]
#[case("VALKEY_URL", "redis+sentinel://a:26379/valkey")]
fn production_refuses_a_cleartext_valkey_url(#[case] variable: &str, #[case] url: &str) {
    let found = problems_with(&[(variable, url)]);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        [variable]
    );
    assert!(!found[0].1.contains(url), "{found:?}");
    for encrypted in [
        "rediss://valkey:6380/0",
        "rediss+sentinel://user:secret@a:26379,b:26379/valkey",
    ] {
        assert!(
            Config::from_args(with(&[(variable, encrypted)])).is_ok(),
            "{variable}"
        );
    }
}

#[test]
fn development_and_test_accept_cleartext_transports() {
    for app_env in ["dev", "test"] {
        let config = Config::from_args(with(&[
            ("APP_ENV", app_env),
            ("DATABASE_URL", "postgres://app:a-password@db:5432/app"),
            ("VALKEY_URL", "redis://valkey:6379/0"),
            ("SMTP_ENCRYPTION", "none"),
            ("KAFKA_SECURITY_PROTOCOL", "plaintext"),
            ("AVATAR_S3_ENDPOINT", "http://minio:9000"),
            ("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "1"),
        ]));

        assert!(config.is_ok(), "{app_env}: {config:?}");
    }
}

#[test]
fn production_refuses_an_http_object_store_endpoint_with_the_s3_driver_only() {
    let endpoint = "http://minio:9000";
    let found = problems_with(&[("AVATAR_S3_ENDPOINT", endpoint)]);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["AVATAR_S3_ENDPOINT"]
    );
    assert!(
        Config::from_args(with(&[("AVATAR_S3_ENDPOINT", "HTTPS://store.example.com")])).is_ok()
    );
    let local = [
        ("AVATAR_STORAGE_DRIVER", "local"),
        ("AVATAR_S3_ENDPOINT", endpoint),
    ];
    assert!(Config::from_args(with(&local)).is_ok());

    let mut args = prod_worker("postgres://app:a-production-password@db:5432/app?sslmode=require");
    args.avatars.s3_endpoint = some(endpoint);
    assert_eq!(worker_variables(&args), ["AVATAR_S3_ENDPOINT"]);
    args.avatars.storage_driver = some("local");
    assert!(WorkerSettings::from_args(&args).is_ok());
}

#[test]
fn production_refuses_the_implicit_consent_and_the_other_environments_keep_it() {
    let found = problems_with(&[("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "1")]);

    assert_eq!(
        found.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["OAUTH_AUTHORIZE_IMPLICIT_CONSENT"]
    );
    assert!(!config_with(&[]).auth.oauth_authorize_implicit_consent);
    for app_env in ["dev", "test"] {
        let config = config_with(&[
            ("APP_ENV", app_env),
            ("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "1"),
        ]);
        assert!(config.auth.oauth_authorize_implicit_consent, "{app_env}");
    }
}

#[rstest]
#[case(1, 1)]
#[case(2, 1)]
#[case(3, 2)]
#[case(10, 9)]
fn the_relay_keeps_one_connection_for_its_claim(#[case] pool: u32, #[case] capacity: usize) {
    assert_eq!(mail_relay_capacity(pool), capacity);
    assert_eq!(
        mail_relay_concurrency_for(DEFAULT_MAIL_RELAY_CONCURRENCY, pool),
        capacity.min(8)
    );
    assert_eq!(mail_relay_concurrency_for(1, pool), 1);
}

#[test]
fn migrate_applies_the_production_tls_rule() {
    let mut args = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));
    args.app_env = None;

    let found = migrate_problems(&args);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_MIGRATION_URL");
    assert!(found[0].1.contains("sslmode"));
}

#[test]
fn migrate_names_the_database_url_when_that_is_the_weak_one_in_prod() {
    let mut args = migrate_args(
        Some("postgres://owner:pw@database:5432/app?sslmode=prefer"),
        None,
    );
    args.app_env = some("prod");

    assert_eq!(migrate_problems(&args)[0].0, "DATABASE_URL");
}

#[test]
fn migrate_accepts_an_encrypted_connection_in_prod() {
    let mut args = migrate_args(
        None,
        Some("postgres://owner:pw@database:5432/app?sslmode=verify-full"),
    );
    args.app_env = some("prod");

    assert!(MigrateSettings::from_args(&args).is_ok());
}

#[test]
fn migrate_rejects_an_unknown_environment() {
    let mut args = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));
    args.app_env = some("staging");

    assert_eq!(migrate_problems(&args)[0].0, "APP_ENV");
}

#[test]
fn migrate_follows_the_declared_pooling() {
    let mut direct_named_pooler = migrate_args(None, Some("postgres://owner:pw@pooler:6432/app"));
    direct_named_pooler.database.pooled = some("false");
    let mut pooled_named_direct = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));
    pooled_named_direct.database.pooled = some("true");

    assert!(MigrateSettings::from_args(&direct_named_pooler).is_ok());
    assert_eq!(
        migrate_problems(&pooled_named_direct)[0].0,
        "DATABASE_MIGRATION_URL"
    );
}

#[test]
fn production_refuses_the_test_two_factor_key_of_the_compose_stacks() {
    let found = problems_with(&[(
        "TWO_FACTOR_ENCRYPTION_KEY",
        "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=",
    )]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "TWO_FACTOR_ENCRYPTION_KEY");
}

#[test]
fn migrate_refuses_a_development_password_in_prod() {
    let mut args = migrate_args(
        None,
        Some("postgres://owner:local-dev-only@database:5432/app?sslmode=require"),
    );
    args.app_env = some("prod");

    let found = migrate_problems(&args);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "DATABASE_MIGRATION_URL");
    assert!(found[0].1.contains("development password"));
}

#[test]
fn an_invalid_database_pooled_is_reported_once_by_migrate() {
    let mut args = migrate_args(None, Some("postgres://owner:pw@database:5432/app"));
    args.database.pooled = some("maybe");

    let found = migrate_problems(&args);

    assert_eq!(
        found,
        [("DATABASE_POOLED", "must be true or false".to_owned())]
    );
}

#[rstest]
#[case("")]
#[case("  ")]
fn an_empty_database_pooled_is_not_declared(#[case] raw: &str) {
    let mut args = valid();
    args.database.pooled = some(raw);

    let config = Config::from_args(args).unwrap();

    assert_eq!(config.database_pooling.declared, None);
}

#[test]
fn the_versions_of_the_privacy_text_are_a_list_and_empty_by_default() {
    let config = |versions: Option<&str>| {
        Config::from_args(ServeArgs {
            app_env: some("dev"),
            database: DatabaseArgs {
                url: some("postgresql://u:p@db:5433/name"),
                ..DatabaseArgs::default()
            },
            app: AppArgs {
                privacy_policy_versions: versions.map(ToOwned::to_owned),
                ..AppArgs::default()
            },
            ..ServeArgs::default()
        })
    };

    assert_eq!(
        config(Some("2026-06-01, 2026-12-01_b"))
            .unwrap()
            .app
            .privacy_policy_versions,
        ["2026-06-01", "2026-12-01_b"]
    );
    assert_eq!(
        config(None).unwrap().app.privacy_policy_versions,
        Vec::<String>::new()
    );
    for wrong in ["a b", "<script>", &"1".repeat(65)] {
        let error = config(Some(wrong)).unwrap_err();
        let [problem] = error.problems() else {
            panic!("one problem is expected: {error:?}");
        };
        assert_eq!(problem.variable, "PRIVACY_POLICY_VERSIONS");
        assert!(!problem.reason.contains(wrong), "{}", problem.reason);
    }
}
