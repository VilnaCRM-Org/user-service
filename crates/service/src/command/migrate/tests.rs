use rstest::rstest;

use std::time::Duration;

use super::report_revert;
use crate::cli::{DatabaseArgs, MigrateArgs};
use crate::config::MigrateSettings;

#[rstest]
#[case(Some(20_260_101_000_000), "reverted 20260101000000\n")]
#[case(None, "nothing to revert\n")]
fn the_revert_report_names_the_version_or_says_there_is_nothing(
    #[case] version: Option<i64>,
    #[case] expected: &str,
) {
    let mut stdout = Vec::new();

    report_revert(version, &mut stdout).unwrap();

    assert_eq!(String::from_utf8(stdout).unwrap(), expected);
}

/// The value that the `migrate` service of the compose file gives `variable`: its text, or the
/// default of a `${NAME:-default}` one.
fn compose_value(variable: &str) -> Option<String> {
    let compose = include_str!("../../../../../docker-compose.yml");
    let service = compose.split("\n  migrate:\n").nth(1)?;
    let service = service.split("\n    restart:").next()?;
    let line = service
        .lines()
        .find_map(|line| line.trim().strip_prefix(&format!("{variable}: ")))?;
    let value = line.trim_matches('\'');
    let default = value.split_once(":-").map_or(value, |(_, rest)| rest);
    Some(default.trim_end_matches('}').to_owned())
}

#[test]
fn the_compose_migrate_service_migrates_over_one_connection_with_a_long_statement_timeout() {
    let settings = MigrateSettings::from_args(&MigrateArgs {
        app_env: Some("test".to_owned()),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@database:5432/app".to_owned()),
            max_connections: compose_value("DATABASE_MAX_CONNECTIONS"),
            statement_timeout: compose_value("DATABASE_STATEMENT_TIMEOUT"),
            ..DatabaseArgs::default()
        },
        migration_url: None,
        wait_timeout: None,
        action: None,
    })
    .unwrap();

    assert_eq!(settings.database.max_connections, 1);
    assert_eq!(settings.database.statement_timeout, Duration::from_secs(60));
}
