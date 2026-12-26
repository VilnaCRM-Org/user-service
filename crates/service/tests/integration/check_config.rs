use std::fs::File;
use std::process::Stdio;

use rstest::rstest;

use crate::support::{Scratch, VALID_ENVIRONMENT, stderr, stdout, valid_with};

const FULL_ENVIRONMENT: [(&str, &str); 24] = [
    ("APP_ENV", "dev"),
    ("APP_HOST", "127.0.0.1"),
    ("APP_PORT", "0"),
    ("LOG_LEVEL", "debug"),
    (
        "DATABASE_URL",
        "postgres://app:local-dev-only@127.0.0.1:5432/app",
    ),
    ("DATABASE_MAX_CONNECTIONS", "5"),
    ("DATABASE_ACQUIRE_TIMEOUT", "1s"),
    ("DATABASE_STATEMENT_TIMEOUT", "2s"),
    ("HEALTH_PROBE_TIMEOUT", "2s"),
    ("HTTP_REQUEST_TIMEOUT", "5s"),
    ("HTTP_MAX_BODY_BYTES", "2048"),
    ("SHUTDOWN_GRACE_PERIOD", "3s"),
    ("FRONTEND_BASE_URL", "http://localhost:3000"),
    ("VALKEY_URL", "redis://127.0.0.1:6379/1"),
    ("VALKEY_COMMAND_TIMEOUT", "100ms"),
    ("JWT_ISSUER", "issuer"),
    ("ACCESS_TOKEN_TTL", "PT2H"),
    ("OAUTH_GITHUB_CLIENT_ID", "id"),
    ("PASSKEY_ALLOWED_ORIGINS", "https://a.test,https://b.test"),
    ("AVATAR_STORAGE_DRIVER", "local"),
    ("SMTP_PORT", "2525"),
    ("KAFKA_SECURITY_PROTOCOL", "ssl"),
    ("FEATURE_FLAGS_OFREP_URL", "http://127.0.0.1:8016"),
    ("GATEWAY_TRUSTED_CIDRS", "10.0.0.0/8,127.0.0.1/32"),
];

#[test]
fn a_valid_environment_exits_0_and_prints_configuration_ok() {
    let scratch = Scratch::new();

    let output = scratch.run(&["check-config"], &VALID_ENVIRONMENT);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("configuration OK\n"));
    assert_eq!(stderr(&output), "");
}

#[test]
fn every_variable_of_the_table_is_accepted_together() {
    let scratch = Scratch::new();

    let output = scratch.run(&["check-config"], &FULL_ENVIRONMENT);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("configuration OK\n"));
}

#[test]
fn flags_replace_variables() {
    let scratch = Scratch::new();

    let output = scratch.run(
        &[
            "check-config",
            "--database-url",
            "postgres://u@h/d",
            "--app-env",
            "dev",
            "--valkey-url",
            "redis://valkey:6379/2",
        ],
        &[],
    );

    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn every_invalid_or_missing_variable_is_named_in_one_run_without_its_value() {
    let scratch = Scratch::new();

    let output = scratch.run(
        &["check-config"],
        &[
            ("DATABASE_URL", "mysql://user:hunter2@h/db"),
            ("APP_PORT", "99999"),
            ("APP_ENV", "staging"),
        ],
    );

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    let lines: Vec<&str> = errors.lines().collect();
    assert_eq!(lines.len(), 3, "{errors}");
    assert!(lines[0].starts_with("APP_ENV: "));
    assert!(lines[1].starts_with("APP_PORT: "));
    assert!(lines[2].starts_with("DATABASE_URL: "));
    assert!(!errors.contains("hunter2"));
    assert!(!errors.contains("99999"));
    assert!(!errors.contains("staging"));
}

#[test]
fn a_malformed_valkey_url_is_named_without_its_value() {
    let scratch = Scratch::new();
    let variables = valid_with(&[("VALKEY_URL", "http://exa mple:6379")]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    assert_eq!(errors, MALFORMED_VALKEY_URL);
    assert!(!errors.contains("exa mple"));
}

#[rstest]
#[case("0")]
#[case("500us")]
#[case("30d")]
fn a_statement_timeout_outside_its_range_is_rejected(#[case] value: &str) {
    let scratch = Scratch::new();
    let variables = valid_with(&[("DATABASE_STATEMENT_TIMEOUT", value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        "DATABASE_STATEMENT_TIMEOUT: must be a duration from 1ms to 24d\n"
    );
}

#[rstest]
#[case::empty_secret("APP_SECRET", "")]
#[case::development_secret("APP_SECRET", "2e222659c5b006df8d0e68cc33913706")]
#[case::empty_oauth_key("OAUTH_ENCRYPTION_KEY", "")]
#[case::development_two_factor_key("TWO_FACTOR_ENCRYPTION_KEY", "local-dev-only")]
#[case::development_mail_key("MAIL_PAYLOAD_ENCRYPTION_KEY", "test")]
fn production_refuses_an_empty_or_development_secret_and_never_prints_it(
    #[case] variable: &str,
    #[case] value: &str,
) {
    let scratch = Scratch::new();
    let variables = valid_with(&[(variable, value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    assert_eq!(
        errors,
        format!(
            "{variable}: must be set to a production secret, not an empty or a development value\n"
        )
    );
}

#[rstest]
#[case::short_app_secret(
    "APP_SECRET",
    "0123456789012345678901234567890",
    "must be at least 32 bytes long in prod"
)]
#[case::short_oauth_key(
    "OAUTH_ENCRYPTION_KEY",
    "0123456789012345678901234567890",
    "must be at least 32 bytes long in prod"
)]
#[case::short_mail_key(
    "MAIL_PAYLOAD_ENCRYPTION_KEY",
    "0123456789012345678901234567890",
    "must be at least 32 bytes long in prod"
)]
#[case::padded_app_secret(
    "APP_SECRET",
    "   012345678901234567890123456789    ",
    "must be at least 32 bytes long in prod"
)]
#[case::two_factor_not_base64(
    "TWO_FACTOR_ENCRYPTION_KEY",
    "integration-test-two-factor-key-not-b64",
    "must be 32 bytes in base64 in prod"
)]
#[case::two_factor_wrong_length(
    "TWO_FACTOR_ENCRYPTION_KEY",
    "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFh",
    "must be 32 bytes in base64 in prod"
)]
fn production_refuses_a_weak_key_and_never_prints_it(
    #[case] variable: &str,
    #[case] value: &str,
    #[case] reason: &str,
) {
    let scratch = Scratch::new();
    let variables = valid_with(&[(variable, value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), format!("{variable}: {reason}\n"));
}

#[rstest]
#[case::jwt_private("JWT_PRIVATE_KEY_FILE", "private")]
#[case::jwt_public("JWT_PUBLIC_KEY_FILE", "public")]
#[case::oauth_private("OAUTH_PRIVATE_KEY_FILE", "other-private")]
fn production_refuses_the_key_pairs_committed_for_the_tests(
    #[case] variable: &str,
    #[case] fixture: &str,
) {
    let scratch = Scratch::new();
    let path = format!(
        "{}/../../tests/support/fixtures/jwt/{fixture}.pem",
        env!("CARGO_MANIFEST_DIR")
    );
    let variables = valid_with(&[(variable, path.as_str())]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        format!("{variable}: must not be a key pair that is committed for the tests\n")
    );
}

#[rstest]
#[case::substring("https://app.example.com")]
#[case::start_only("^https://app\\.example\\.com")]
#[case::end_only("https://app\\.example\\.com$")]
#[case::loose_branch("^https://app\\.example\\.com$|example")]
fn production_refuses_a_cors_pattern_that_is_not_anchored(#[case] value: &str) {
    let scratch = Scratch::new();
    let variables = valid_with(&[("CORS_ALLOW_ORIGIN", value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    let errors = stderr(&output);
    assert!(
        errors.starts_with("CORS_ALLOW_ORIGIN: must be anchored"),
        "{errors}"
    );
    assert_eq!(errors.lines().count(), 1);
}

#[test]
fn production_accepts_an_anchored_cors_pattern() {
    let scratch = Scratch::new();
    let variables = valid_with(&[("CORS_ALLOW_ORIGIN", "^https://app\\.example\\.com$")]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(0));
}

#[rstest]
#[case::empty("")]
#[case::blank("   ")]
fn production_refuses_the_s3_driver_without_an_endpoint(#[case] value: &str) {
    let scratch = Scratch::new();
    let variables = valid_with(&[("AVATAR_S3_ENDPOINT", value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    assert!(
        errors.starts_with("AVATAR_S3_ENDPOINT: is required in prod"),
        "{errors}"
    );
    assert_eq!(errors.lines().count(), 1);
}

#[test]
fn production_accepts_the_local_driver_without_an_endpoint() {
    let scratch = Scratch::new();
    let variables = valid_with(&[
        ("AVATAR_STORAGE_DRIVER", "local"),
        ("AVATAR_S3_ENDPOINT", ""),
    ]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("configuration OK\n"));
}

#[rstest]
#[case::missing("")]
#[case::http("http://app.example.com")]
#[case::with_path("https://app.example.com/app")]
#[case::not_a_url("app")]
fn production_refuses_a_frontend_base_url_that_is_not_an_https_origin(#[case] value: &str) {
    let scratch = Scratch::new();
    let variables = valid_with(&[("FRONTEND_BASE_URL", value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    let errors = stderr(&output);
    assert!(errors.starts_with("FRONTEND_BASE_URL: "), "{errors}");
    assert_eq!(errors.lines().count(), 1);
}

#[test]
fn a_development_environment_needs_no_secret_and_falls_back_to_the_local_frontend() {
    let scratch = Scratch::new();
    let variables = [VALID_ENVIRONMENT[0], ("APP_ENV", "dev")];

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("configuration OK\n"));
}

#[test]
fn the_help_lists_every_flag_and_never_a_value() {
    let scratch = Scratch::new();
    let variables = [
        ("DATABASE_URL", "postgres://u:topsecret@h/db"),
        ("APP_SECRET", "credentialvalue"),
        ("APP_PORT", "4242"),
    ];

    let serve = scratch.run(&["serve", "--help"], &variables);
    let root = scratch.run(&["--help"], &variables);

    for output in [&serve, &root] {
        assert_eq!(output.status.code(), Some(0));
        let text = stdout(output);
        assert!(!text.contains("topsecret"));
        assert!(!text.contains("credentialvalue"));
        assert!(!text.contains("4242"));
    }
    let help = stdout(&serve)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for flag in [
        "--app-env",
        "--app-host",
        "--app-port",
        "--log-level",
        "--database-url",
        "--database-max-connections",
        "--database-acquire-timeout",
        "--database-statement-timeout",
        "--app-secret",
        "--frontend-base-url",
        "--valkey-url",
        "--jwt-issuer",
        "--access-token-ttl",
        "--oauth-github-client-id",
        "--passkey-rp-id",
        "--avatar-storage-driver",
        "--smtp-host",
        "--kafka-bootstrap-servers",
        "--feature-flags-ofrep-url",
        "--user-batch-max-size",
        "--password-reset-rate-limit-max-requests",
        "--gateway-trusted-cidrs",
        "--health-probe-timeout",
        "--http-request-timeout",
        "--http-header-read-timeout",
        "--http-max-body-bytes",
        "--shutdown-grace-period",
    ] {
        assert!(help.contains(flag), "{flag} is missing from the help");
    }
    assert!(help.contains("[env: DATABASE_URL]"), "{help}");
    assert!(help.contains("[env: APP_SECRET]"));
    assert!(stdout(&root).contains("check-config"));
}

#[test]
fn the_version_is_the_package_version() {
    let scratch = Scratch::new();

    let output = scratch.run(&["--version"], &[]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        format!("service {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[rstest]
#[case(&["frobnicate"])]
#[case(&["check-config", "--frobnicate"])]
#[case(&[])]
fn a_usage_error_exits_2_with_the_text_on_stderr(#[case] arguments: &[&str]) {
    let scratch = Scratch::new();

    let output = scratch.run(arguments, &VALID_ENVIRONMENT);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("Usage:"));
}

#[test]
fn the_env_file_of_the_working_directory_is_loaded() {
    let scratch = Scratch::new();
    scratch.write(
        ".env",
        "APP_ENV=dev\nDB_USER=u\nDATABASE_URL=postgres://${DB_USER}:p@h/d\n",
    );

    let output = scratch.run(&["check-config"], &[]);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("configuration OK\n"));
}

#[test]
fn the_process_environment_wins_over_the_env_file() {
    let scratch = Scratch::new();
    scratch.write(".env", "APP_PORT=9000\n");

    let invalid_in_the_process = scratch.run(
        &["check-config"],
        &valid_with(&[("APP_PORT", "not-a-port")]),
    );
    scratch.write(".env", "APP_PORT=not-a-port\n");
    let valid_in_the_process = scratch.run(&["check-config"], &valid_with(&[("APP_PORT", "9001")]));

    assert_eq!(invalid_in_the_process.status.code(), Some(2));
    assert!(stderr(&invalid_in_the_process).starts_with("APP_PORT: "));
    assert_eq!(valid_in_the_process.status.code(), Some(0));
}

#[test]
fn a_directory_without_an_env_file_has_no_configuration() {
    let scratch = Scratch::new();
    assert!(!scratch.path().join(".env").exists());

    let output = scratch.run(&["check-config"], &[]);

    assert_eq!(output.status.code(), Some(2));
    let errors = stderr(&output);
    assert_eq!(errors, "DATABASE_URL: is required\n");
}

#[test]
fn a_failed_write_of_the_success_line_exits_1() {
    let scratch = Scratch::new();
    let mut command = scratch.service(&["check-config"], &VALID_ENVIRONMENT);
    command.stdout(Stdio::from(
        File::options().write(true).open("/dev/full").unwrap(),
    ));

    let output = command.output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with("error: "));
}

#[test]
fn a_failed_write_of_a_problem_line_exits_1() {
    let scratch = Scratch::new();
    let mut command = scratch.service(&["check-config"], &[]);
    command.stderr(Stdio::from(
        File::options().write(true).open("/dev/full").unwrap(),
    ));

    let output = command.output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_failed_write_of_the_help_exits_1() {
    let scratch = Scratch::new();
    let mut command = scratch.service(&["--help"], &[]);
    command.stdout(Stdio::from(
        File::options().write(true).open("/dev/full").unwrap(),
    ));

    let output = command.output().unwrap();

    assert_eq!(output.status.code(), Some(1));
}

#[rstest]
#[case::no_ssl_mode(
    "DATABASE_URL",
    "postgres://app:integration-test-password@127.0.0.1:5432/app",
    "must set sslmode=require, verify-ca or verify-full in prod"
)]
#[case::ssl_disabled(
    "DATABASE_URL",
    "postgres://app:integration-test-password@127.0.0.1:5432/app?sslmode=disable",
    "must set sslmode=require, verify-ca or verify-full in prod"
)]
#[case::cleartext_valkey(
    "VALKEY_URL",
    "redis://127.0.0.1:6379/0",
    "must be a rediss:// or rediss+sentinel:// URL in prod"
)]
#[case::cleartext_lockout_valkey(
    "VALKEY_LOCKOUT_URL",
    "redis://127.0.0.1:6379/1",
    "must be a rediss:// or rediss+sentinel:// URL in prod"
)]
#[case::cleartext_smtp(
    "SMTP_ENCRYPTION",
    "none",
    "must be starttls or tls in prod: the relay is never reached in cleartext"
)]
#[case::plaintext_kafka(
    "KAFKA_SECURITY_PROTOCOL",
    "plaintext",
    "must be ssl or sasl_ssl in prod: the brokers are never reached in cleartext"
)]
#[case::http_object_store(
    "AVATAR_S3_ENDPOINT",
    "http://minio.example.com:9000",
    "must be an https:// URL in prod: the credentials and the avatars never cross the network in cleartext"
)]
#[case::implicit_consent(
    "OAUTH_AUTHORIZE_IMPLICIT_CONSENT",
    "1",
    "must be off in prod: every authorization request is granted without the consent of the user"
)]
fn production_refuses_a_cleartext_connection_and_an_implicit_consent(
    #[case] variable: &str,
    #[case] value: &str,
    #[case] reason: &str,
) {
    let scratch = Scratch::new();
    let variables = valid_with(&[(variable, value)]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), format!("{variable}: {reason}\n"));
}

#[test]
fn production_accepts_the_encrypted_transports_and_sasl_over_tls() {
    let scratch = Scratch::new();
    let variables = valid_with(&[
        (
            "DATABASE_URL",
            "postgres://app:integration-test-password@127.0.0.1:5432/app?sslmode=verify-full",
        ),
        ("KAFKA_SECURITY_PROTOCOL", "sasl_ssl"),
        ("KAFKA_SASL_MECHANISM", "SCRAM-SHA-512"),
        ("KAFKA_SASL_USERNAME", "user-service"),
        ("KAFKA_SASL_PASSWORD", "integration-test-kafka-password"),
        ("SMTP_ENCRYPTION", "tls"),
    ]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("configuration OK\n"));
}

#[test]
fn production_sasl_over_tls_needs_its_mechanism_user_and_password() {
    let scratch = Scratch::new();
    let variables = valid_with(&[("KAFKA_SECURITY_PROTOCOL", "sasl_ssl")]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "KAFKA_SASL_MECHANISM: must be PLAIN, SCRAM-SHA-256 or SCRAM-SHA-512 with a SASL protocol\n"
    );
}

#[test]
fn development_keeps_the_cleartext_defaults_and_the_implicit_consent() {
    let scratch = Scratch::new();
    let variables = valid_with(&[
        ("APP_ENV", "dev"),
        ("DATABASE_URL", "postgres://app:local@127.0.0.1:5432/app"),
        ("VALKEY_URL", "redis://127.0.0.1:6379/0"),
        ("SMTP_ENCRYPTION", "none"),
        ("KAFKA_SECURITY_PROTOCOL", "plaintext"),
        ("AVATAR_S3_ENDPOINT", "http://127.0.0.1:9000"),
        ("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "1"),
    ]);

    let output = scratch.run(&["check-config"], &variables);

    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn the_report_names_how_the_pooler_setting_was_decided() {
    let scratch = Scratch::new();

    let guessed = scratch.run(&["check-config"], &VALID_ENVIRONMENT);
    let declared = scratch.run(
        &["check-config"],
        &valid_with(&[("DATABASE_POOLED", "false")]),
    );

    assert_eq!(
        stdout(&guessed),
        "configuration OK\nDATABASE_POOLED: false (guessed from DATABASE_URL)\n"
    );
    assert_eq!(
        stdout(&declared),
        "configuration OK\nDATABASE_POOLED: false (declared)\n"
    );
}

const MALFORMED_VALKEY_URL: &str =
    "VALKEY_URL: must be a redis://, rediss://, redis+sentinel:// or rediss+sentinel:// URL\n";
