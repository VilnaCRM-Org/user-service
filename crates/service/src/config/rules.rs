//! The rules that relate a variable to the environment or to another variable: what production
//! refuses, the frontend origin and the order of the timeouts.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use std::str::FromStr as _;

use sqlx::postgres::{PgConnectOptions, PgSslMode};

use super::avatars::AvatarsSettings;
use super::kafka::KafkaSettings;
use super::mail::MailSettings;
use super::read::{Collector, Secret};
use super::valkey::ValkeySettings;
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
    "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=",
];

/// The origin the dev and test environments use when `FRONTEND_BASE_URL` is empty.
pub const DEVELOPMENT_FRONTEND_BASE_URL: &str = "http://localhost:3000";

/// The fewest bytes of an application secret or an encryption key in production.
pub const MIN_SECRET_BYTES: usize = 32;

/// The length of the key of the two-factor cipher (AES-256), in bytes.
const TWO_FACTOR_KEY_BYTES: usize = 32;

/// SHA-256 fingerprints (lower-case hexadecimal, the PEM without trailing white space) of the key
/// pairs that are committed under `tests/support/fixtures/jwt/`. No production key may be one.
pub const FIXTURE_KEY_FINGERPRINTS: &[&str] = &[
    "5a7393b446b742002d4f95ce64cb32ea66b9613cec39fb5f799b98564613c8bf",
    "3d2acc28c8bf788c05d41f7d798c2424e7e67ec138b781ce11fba9a2c0471cc5",
    "18236471ab99e03059daaf4baef7713c438bca07dcbdab9fcb2215eb9d25022d",
];

/// What a secret must be in production besides set and not a development value.
#[derive(Clone, Copy)]
enum Strength {
    /// Nothing more.
    Any,
    /// At least this many bytes of key material: white space around the value does not count.
    Bytes(usize),
    /// Base64 of exactly this many bytes.
    Base64Key(usize),
}

impl Strength {
    /// Why `value` is too weak, if it is.
    fn weakness(self, value: &str) -> Option<String> {
        match self {
            Self::Any => None,
            Self::Bytes(least) => (value.trim().len() < least)
                .then(|| format!("must be at least {least} bytes long in prod")),
            Self::Base64Key(bytes) => (STANDARD.decode(value).map(|key| key.len()).ok()
                != Some(bytes))
            .then(|| format!("must be {bytes} bytes in base64 in prod")),
        }
    }
}

/// A secret the service cannot run without in production.
struct Required<'a> {
    variable: &'static str,
    secret: &'a Secret,
    strength: Strength,
}

impl<'a> Required<'a> {
    const fn any(variable: &'static str, secret: &'a Secret) -> Self {
        Self {
            variable,
            secret,
            strength: Strength::Any,
        }
    }
}

/// Applies every rule of the finished configuration.
pub(super) fn check(collector: &mut Collector, config: &mut Config) {
    frontend(collector, config);
    if config.app_env == AppEnv::Prod {
        production_secrets(collector, &required_secrets(config));
        database_password(collector, "DATABASE_URL", config.database.url.as_str());
        database_transport(collector, "DATABASE_URL", config.database.url.as_str());
        smtp_transport(collector, &config.mail);
        kafka_transport(collector, &config.kafka);
        if let Err((variable, reason)) = config.kafka.client() {
            collector.reject(variable, reason);
        }
        valkey_transport(collector, &config.valkey);
        provider_base_url(collector, config);
        avatar_endpoint(collector, config);
        implicit_consent(collector, config);
        fixture_keys(collector, config);
        cors_origin(collector, &config.app.cors_allow_origin);
    }
    if let Err((variable, reason)) = config.valkey.ca_pem() {
        collector.reject(variable, reason);
    }
    signing_pair(collector, config);
    timeouts(collector, config);
    outbox_lease(collector, &config.kafka);
}

/// The two JWT files must be one key pair in every environment: with two halves that do not match,
/// the service refuses every token that it signs itself. A file that cannot be read, or is no key,
/// is left to the readiness check.
fn signing_pair(collector: &mut Collector, config: &Config) {
    let Some((private, public)) = std::fs::read(&config.auth.jwt_private_key_file)
        .ok()
        .and_then(|pem| EncodingKey::from_rsa_pem(&pem).ok())
        .zip(
            std::fs::read(&config.auth.jwt_public_key_file)
                .ok()
                .and_then(|pem| DecodingKey::from_rsa_pem(&pem).ok()),
        )
    else {
        return;
    };
    let mut validation = Validation::new(Algorithm::RS256);
    validation.required_spec_claims.clear();
    validation.validate_exp = false;
    let verified = jsonwebtoken::encode(&Header::new(Algorithm::RS256), &json!({}), &private)
        .and_then(|token| jsonwebtoken::decode::<Value>(&token, &public, &validation));
    if verified.is_err() {
        collector.reject(
            "JWT_PUBLIC_KEY_FILE",
            "must be the public half of the key in JWT_PRIVATE_KEY_FILE",
        );
    }
}

/// What `outbox-relay`, `consume`, `reap`, `redrive` and `replay-outbox` hold: the same rules as
/// `serve` for the secrets that they read.
pub(super) fn check_worker(
    collector: &mut Collector,
    app_env: AppEnv,
    database_url: &str,
    (kafka, avatars): (&KafkaSettings, &AvatarsSettings),
) {
    outbox_lease(collector, kafka);
    if app_env == AppEnv::Prod {
        let secrets: Vec<_> = kafka_secret(kafka)
            .into_iter()
            .chain(avatar_secret(avatars))
            .collect();
        production_secrets(collector, &secrets);
        database_password(collector, "DATABASE_URL", database_url);
        database_transport(collector, "DATABASE_URL", database_url);
        kafka_transport(collector, kafka);
        avatar_scheme(collector, avatars);
    }
}

/// What `mail-relay` holds: the key of the payloads, the SMTP password and the database.
pub(super) fn check_mail_worker(
    collector: &mut Collector,
    app_env: AppEnv,
    database_url: &str,
    mail: &MailSettings,
) {
    if app_env == AppEnv::Prod {
        let secrets: Vec<_> = std::iter::once(Required {
            variable: "MAIL_PAYLOAD_ENCRYPTION_KEY",
            secret: &mail.payload_encryption_key,
            strength: Strength::Bytes(MIN_SECRET_BYTES),
        })
        .chain(smtp_secret(mail))
        .collect();
        production_secrets(collector, &secrets);
        database_password(collector, "DATABASE_URL", database_url);
        database_transport(collector, "DATABASE_URL", database_url);
        smtp_transport(collector, mail);
    }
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

fn production_secrets(collector: &mut Collector, secrets: &[Required<'_>]) {
    for required in secrets {
        let value = required.secret.expose();
        if value.trim().is_empty() || DEVELOPMENT_SECRETS.contains(&value.trim()) {
            collector.reject(
                required.variable,
                "must be set to a production secret, not an empty or a development value",
            );
        } else if let Some(reason) = required.strength.weakness(value) {
            collector.reject(required.variable, reason);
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
            strength: Strength::Bytes(MIN_SECRET_BYTES),
        },
        Required {
            variable: "OAUTH_ENCRYPTION_KEY",
            secret: &config.auth.oauth_encryption_key,
            strength: Strength::Bytes(MIN_SECRET_BYTES),
        },
        Required {
            variable: "TWO_FACTOR_ENCRYPTION_KEY",
            secret: &config.auth.two_factor_encryption_key,
            strength: Strength::Base64Key(TWO_FACTOR_KEY_BYTES),
        },
        Required {
            variable: "MAIL_PAYLOAD_ENCRYPTION_KEY",
            secret: &config.mail.payload_encryption_key,
            strength: Strength::Bytes(MIN_SECRET_BYTES),
        },
    ];
    secrets.extend(integration_secrets(config));
    secrets
}

fn integration_secrets(config: &Config) -> Vec<Required<'_>> {
    let social = &config.social;
    let providers = [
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
    ];
    smtp_secret(&config.mail)
        .into_iter()
        .chain(kafka_secret(&config.kafka))
        .chain(avatar_secret(&config.avatars))
        .chain(
            providers
                .into_iter()
                .filter(|(enabled, _, _)| *enabled)
                .map(|(_, variable, secret)| Required::any(variable, secret)),
        )
        .collect()
}

fn smtp_secret(mail: &MailSettings) -> Option<Required<'_>> {
    (!mail.smtp_username.is_empty()).then(|| Required::any("SMTP_PASSWORD", &mail.smtp_password))
}

fn kafka_secret(kafka: &KafkaSettings) -> Option<Required<'_>> {
    (!kafka.sasl_mechanism.is_empty())
        .then(|| Required::any("KAFKA_SASL_PASSWORD", &kafka.sasl_password))
}

fn avatar_secret(avatars: &AvatarsSettings) -> Option<Required<'_>> {
    (!avatars.s3_access_key_id.is_empty())
        .then(|| Required::any("AVATAR_S3_SECRET_ACCESS_KEY", &avatars.s3_secret_access_key))
}

/// The password of the database URL must not be a development value either.
pub(super) fn database_password(collector: &mut Collector, variable: &'static str, url: &str) {
    if DEVELOPMENT_SECRETS
        .iter()
        .any(|development| url.contains(&format!(":{development}@")))
    {
        collector.reject(variable, "must not use a development password in prod");
    }
}

/// The key files of production must not be the key pairs that are committed for the tests. A file
/// that cannot be read is left to the readiness check.
fn fixture_keys(collector: &mut Collector, config: &Config) {
    let auth = &config.auth;
    for (variable, path) in [
        ("JWT_PRIVATE_KEY_FILE", &auth.jwt_private_key_file),
        ("JWT_PUBLIC_KEY_FILE", &auth.jwt_public_key_file),
        ("OAUTH_PRIVATE_KEY_FILE", &auth.oauth_private_key_file),
        ("OAUTH_PUBLIC_KEY_FILE", &auth.oauth_public_key_file),
    ] {
        let is_fixture = std::fs::read(path)
            .is_ok_and(|pem| FIXTURE_KEY_FINGERPRINTS.contains(&fingerprint(&pem).as_str()));
        if is_fixture {
            collector.reject(
                variable,
                "must not be a key pair that is committed for the tests",
            );
        }
    }
}

/// The SHA-256 of `pem` without its trailing white space, in lower-case hexadecimal.
#[must_use]
pub fn fingerprint(pem: &[u8]) -> String {
    hexadecimal(&Sha256::digest(pem.trim_ascii_end()))
}

/// `bytes` in lower-case hexadecimal.
pub(crate) fn hexadecimal(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

/// `CORS_ALLOW_ORIGIN` is matched anywhere in the origin, so in prod it must be anchored at both
/// ends and must not be an alternation of which one branch is not; the default, which matches
/// nothing, stays valid.
fn cors_origin(collector: &mut Collector, pattern: &str) {
    if pattern == "(?!)" || anchored(pattern) {
        return;
    }
    collector.reject(
        "CORS_ALLOW_ORIGIN",
        "must be anchored with ^ and $ in prod, such as ^https://app\\.example\\.com$",
    );
}

fn anchored(pattern: &str) -> bool {
    pattern.starts_with('^')
        && pattern.ends_with('$')
        && !pattern.ends_with("\\$")
        && !has_top_level_alternation(pattern)
}

/// Whether a `|` outside every group and class splits the pattern in branches.
fn has_top_level_alternation(pattern: &str) -> bool {
    let (mut depth, mut in_class, mut escaped) = (0_usize, false, false);
    for character in pattern.chars() {
        match (escaped, in_class, character) {
            (true, ..) => escaped = false,
            (false, _, '\\') => escaped = true,
            (false, true, ']') => in_class = false,
            (false, false, '[') => in_class = true,
            (false, false, '(') => depth = depth.saturating_add(1),
            (false, false, ')') => depth = depth.saturating_sub(1),
            (false, false, '|') if depth == 0 => return true,
            _ => {}
        }
    }
    false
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
    avatar_scheme(collector, &config.avatars);
}

/// The object store is reached over TLS in prod: an `http://` endpoint is refused with the s3
/// driver (the local driver reaches no endpoint).
fn avatar_scheme(collector: &mut Collector, avatars: &AvatarsSettings) {
    let cleartext = avatars.storage_driver == "s3"
        && avatars
            .s3_endpoint
            .as_deref()
            .is_some_and(|endpoint| has_scheme(endpoint, "http://"));
    if cleartext {
        collector.reject(
            "AVATAR_S3_ENDPOINT",
            "must be an https:// URL in prod: the credentials and the avatars never cross the network in cleartext",
        );
    }
}

/// Whether `value` starts with `scheme`, whatever the case of the scheme.
fn has_scheme(value: &str, scheme: &str) -> bool {
    value
        .get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

/// PostgreSQL is reached over TLS in prod: `sslmode` must be `require`, `verify-ca` or
/// `verify-full`. The mode is read as the connection reads it (the URL, then `PGSSLMODE`).
pub(super) fn database_transport(collector: &mut Collector, variable: &'static str, url: &str) {
    let encrypted = PgConnectOptions::from_str(url).is_ok_and(|options| {
        matches!(
            options.get_ssl_mode(),
            PgSslMode::Require | PgSslMode::VerifyCa | PgSslMode::VerifyFull
        )
    });
    if !encrypted {
        collector.reject(
            variable,
            "must set sslmode=require, verify-ca or verify-full in prod",
        );
    }
}

/// The SMTP relay is reached over TLS in prod: `starttls` or `tls`, never `none`.
fn smtp_transport(collector: &mut Collector, mail: &MailSettings) {
    if mail.smtp_encryption == "none" {
        collector.reject(
            "SMTP_ENCRYPTION",
            "must be starttls or tls in prod: the relay is never reached in cleartext",
        );
    }
}

/// Kafka is reached over TLS in prod: `ssl` or `sasl_ssl`, never a plaintext protocol.
fn kafka_transport(collector: &mut Collector, kafka: &KafkaSettings) {
    if matches!(
        kafka.security_protocol.as_str(),
        "plaintext" | "sasl_plaintext"
    ) {
        collector.reject(
            "KAFKA_SECURITY_PROTOCOL",
            "must be ssl or sasl_ssl in prod: the brokers are never reached in cleartext",
        );
    }
}

/// Valkey is reached over TLS in prod: `rediss://` or `rediss+sentinel://`, for the cache and for the lockout counters.
fn valkey_transport(collector: &mut Collector, valkey: &ValkeySettings) {
    for (variable, url) in [
        ("VALKEY_URL", valkey.url.as_str()),
        ("VALKEY_LOCKOUT_URL", valkey.lockout_url.as_str()),
    ] {
        if !url.is_empty()
            && !has_scheme(url, "rediss://")
            && !has_scheme(url, "rediss+sentinel://")
        {
            collector.reject(
                variable,
                "must be a rediss:// or rediss+sentinel:// URL in prod",
            );
        }
    }
}

/// The authorization endpoint of prod always asks the user: a grant of every request of a
/// signed-in user without a consent screen is for the test and QA stacks.
fn implicit_consent(collector: &mut Collector, config: &Config) {
    if config.auth.oauth_authorize_implicit_consent {
        collector.reject(
            "OAUTH_AUTHORIZE_IMPLICIT_CONSENT",
            "must be off in prod: every authorization request is granted without the consent of the user",
        );
    }
}

/// The relations between the timeouts: a probe waits at least as long as the calls it makes, and a
/// request outlives a probe. The check of the cache makes a connection and two commands, and has to
/// have time left to ask the standby after them.
fn timeouts(collector: &mut Collector, config: &Config) {
    at_least(
        collector,
        ("HEALTH_PROBE_TIMEOUT", config.health_probe_timeout),
        ("DATABASE_ACQUIRE_TIMEOUT", config.database.acquire_timeout),
    );
    let valkey = &config.valkey;
    let check = valkey
        .connect_timeout
        .saturating_add(valkey.command_timeout.saturating_mul(2));
    if config.health_probe_timeout <= check {
        collector.reject(
            "HEALTH_PROBE_TIMEOUT",
            "must be longer than VALKEY_CONNECT_TIMEOUT and two VALKEY_COMMAND_TIMEOUT",
        );
    }
    if config.request_timeout <= config.health_probe_timeout {
        collector.reject(
            "HTTP_REQUEST_TIMEOUT",
            "must be longer than HEALTH_PROBE_TIMEOUT",
        );
    }
}

/// The lease on claimed outbox rows must outlast a publish: a publish that the delivery timeout
/// still allows must end before the lease does, or another relay could claim the row meanwhile.
fn outbox_lease(collector: &mut Collector, kafka: &KafkaSettings) {
    if kafka.outbox_lease <= kafka.delivery_timeout {
        collector.reject(
            "OUTBOX_LEASE_MS",
            "must be longer than KAFKA_DELIVERY_TIMEOUT_MS",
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
