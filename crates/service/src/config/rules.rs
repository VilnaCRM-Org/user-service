//! The rules that relate a variable to the environment or to another variable: what production
//! refuses, the frontend origin and the order of the timeouts.

use std::time::Duration;

use super::read::{Collector, Secret};
use super::{AppEnv, Config};

/// The values that the committed `.env` files and the PHP service carried. No deployment may use
/// one of them as a secret, however it reaches the service.
pub const DEVELOPMENT_SECRETS: &[&str] = &[
    "2e222659c5b006df8d0e68cc33913706",
    "local-dev-only",
    "local-dev-only-app-secret",
    "local-dev-only-oauth-encryption-key",
    "local-dev-only-two-factor-encryption-key",
    "local-dev-only-mail-payload-encryption-key",
    "secret",
    "test",
    "fake",
    "changeme",
];

/// The origin the dev and test environments use when `FRONTEND_BASE_URL` is empty.
pub const DEVELOPMENT_FRONTEND_BASE_URL: &str = "http://localhost:3000";

/// A secret the service cannot run without in production.
struct Required<'a> {
    variable: &'static str,
    secret: &'a Secret,
}

/// Applies every rule of the finished configuration.
pub(super) fn check(collector: &mut Collector, config: &mut Config) {
    frontend(collector, config);
    if config.app_env == AppEnv::Prod {
        production_secrets(collector, config);
        database_password(collector, config);
        provider_base_url(collector, config);
        avatar_endpoint(collector, config);
    }
    timeouts(collector, config);
}

/// `FRONTEND_BASE_URL`: an `https` origin without a path in prod; `http` is also allowed in dev
/// and test, where an empty value falls back to the development origin.
fn frontend(collector: &mut Collector, config: &mut Config) {
    let prod = config.app_env == AppEnv::Prod;
    let value = config.app.frontend_base_url.trim();
    if value.is_empty() {
        if prod {
            collector.reject("FRONTEND_BASE_URL", "is required in prod");
        } else {
            DEVELOPMENT_FRONTEND_BASE_URL.clone_into(&mut config.app.frontend_base_url);
        }
        return;
    }
    let scheme_ok = value.starts_with("https://") || (!prod && value.starts_with("http://"));
    let origin = super::read::origin(value).is_ok();
    if !scheme_ok || !origin {
        let reason = if prod {
            "must be an https origin without a path, such as https://app.example.com"
        } else {
            "must be an http or https origin without a path, such as https://app.example.com"
        };
        collector.reject("FRONTEND_BASE_URL", reason);
    }
}

fn production_secrets(collector: &mut Collector, config: &Config) {
    for required in required_secrets(config) {
        let value = required.secret.expose();
        if value.trim().is_empty() || DEVELOPMENT_SECRETS.contains(&value) {
            collector.reject(
                required.variable,
                "must be set to a production secret, not an empty or a development value",
            );
        }
    }
}

/// The secrets that production needs: the always-needed keys, and the credentials of every
/// integration that is switched on.
fn required_secrets(config: &Config) -> Vec<Required<'_>> {
    let mut secrets = vec![
        Required {
            variable: "APP_SECRET",
            secret: &config.app.secret,
        },
        Required {
            variable: "OAUTH_ENCRYPTION_KEY",
            secret: &config.auth.oauth_encryption_key,
        },
        Required {
            variable: "TWO_FACTOR_ENCRYPTION_KEY",
            secret: &config.auth.two_factor_encryption_key,
        },
        Required {
            variable: "MAIL_PAYLOAD_ENCRYPTION_KEY",
            secret: &config.mail.payload_encryption_key,
        },
    ];
    secrets.extend(integration_secrets(config));
    secrets
}

fn integration_secrets(config: &Config) -> Vec<Required<'_>> {
    let social = &config.social;
    [
        (
            !config.mail.smtp_username.is_empty(),
            "SMTP_PASSWORD",
            &config.mail.smtp_password,
        ),
        (
            !config.kafka.sasl_mechanism.is_empty(),
            "KAFKA_SASL_PASSWORD",
            &config.kafka.sasl_password,
        ),
        (
            !config.avatars.s3_access_key_id.is_empty(),
            "AVATAR_S3_SECRET_ACCESS_KEY",
            &config.avatars.s3_secret_access_key,
        ),
        (
            !social.github_client_id.is_empty(),
            "OAUTH_GITHUB_CLIENT_SECRET",
            &social.github_client_secret,
        ),
        (
            !social.google_client_id.is_empty(),
            "OAUTH_GOOGLE_CLIENT_SECRET",
            &social.google_client_secret,
        ),
        (
            !social.facebook_client_id.is_empty(),
            "OAUTH_FACEBOOK_CLIENT_SECRET",
            &social.facebook_client_secret,
        ),
        (
            !social.twitter_client_id.is_empty(),
            "OAUTH_TWITTER_CLIENT_SECRET",
            &social.twitter_client_secret,
        ),
    ]
    .into_iter()
    .filter(|(enabled, _, _)| *enabled)
    .map(|(_, variable, secret)| Required { variable, secret })
    .collect()
}

/// The password of the database URL must not be a development value either.
fn database_password(collector: &mut Collector, config: &Config) {
    let url = config.database.url.as_str();
    if DEVELOPMENT_SECRETS
        .iter()
        .any(|development| url.contains(&format!(":{development}@")))
    {
        collector.reject(
            "DATABASE_URL",
            "must not use a development password in prod",
        );
    }
}

/// A stand-in for the social providers is for the load-test and Schemathesis stacks only.
fn provider_base_url(collector: &mut Collector, config: &Config) {
    if config.social.provider_base_url.is_some() {
        collector.reject(
            "OAUTH_PROVIDER_BASE_URL",
            "must be empty in prod: the providers are the real ones",
        );
    }
}

/// The s3 driver needs an endpoint in prod: without one the object store falls back to the regional
/// AWS endpoint, and the avatars are stored at a provider this service does not use (R2).
fn avatar_endpoint(collector: &mut Collector, config: &Config) {
    if config.avatars.storage_driver == "s3" && config.avatars.s3_endpoint.is_none() {
        collector.reject(
            "AVATAR_S3_ENDPOINT",
            "is required in prod with the s3 storage driver, such as https://<account>.r2.cloudflarestorage.com",
        );
    }
}

/// The relations between the timeouts: a probe waits at least as long as the calls it makes, and a
/// request outlives a probe.
fn timeouts(collector: &mut Collector, config: &Config) {
    at_least(
        collector,
        ("HEALTH_PROBE_TIMEOUT", config.health_probe_timeout),
        ("DATABASE_ACQUIRE_TIMEOUT", config.database.acquire_timeout),
    );
    at_least(
        collector,
        ("HEALTH_PROBE_TIMEOUT", config.health_probe_timeout),
        ("VALKEY_COMMAND_TIMEOUT", config.valkey.command_timeout),
    );
    if config.request_timeout <= config.health_probe_timeout {
        collector.reject(
            "HTTP_REQUEST_TIMEOUT",
            "must be longer than HEALTH_PROBE_TIMEOUT",
        );
    }
}

fn at_least(
    collector: &mut Collector,
    (variable, value): (&'static str, Duration),
    (other_name, other): (&str, Duration),
) {
    if value < other {
        collector.reject(variable, format!("must not be shorter than {other_name}"));
    }
}
