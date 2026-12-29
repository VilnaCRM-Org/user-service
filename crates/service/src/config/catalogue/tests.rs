use std::collections::BTreeSet;

use super::{Fallback, GROUPS, find};

/// Every variable of the catalogue with the default it must have. The rows that come from the PHP
/// service carry its default (`.env` of the PHP tree); the secrets and the redirect URIs, whose PHP
/// defaults were development values or derived from `API_BASE_URL`, are empty here and derived or
/// refused in prod by the rules.
const EXPECTED_DEFAULTS: &[(&str, &str)] = &[
    ("ACCEPTED_KEY_CHANGES", ""),
    ("ACCESS_TOKEN_TTL", "PT1H"),
    ("ACCOUNT_NOTIFICATIONS_ENABLED", "false"),
    ("API_BASE_URL", "https://localhost"),
    ("APP_SECRET", ""),
    ("AUTH_ACCESS_TOKEN_TTL_SECONDS", "900"),
    ("AUTH_CODE_TTL", "PT10M"),
    ("AUTH_REMEMBER_ME_COOKIE_MAX_AGE", "2592000"),
    ("AUTH_REMEMBER_ME_SESSION_TTL_SECONDS", "2592000"),
    ("AUTH_STANDARD_COOKIE_MAX_AGE", "900"),
    ("AUTH_STANDARD_SESSION_TTL_SECONDS", "900"),
    ("AVATAR_MAX_BYTES", "2097152"),
    ("AVATAR_MAX_DIMENSION", "4096"),
    ("AVATAR_MAX_PIXELS", "16000000"),
    ("AVATAR_PUBLIC_BASE_URL", "https://cdn.example.com"),
    ("AVATAR_S3_ACCESS_KEY_ID", ""),
    ("AVATAR_S3_BUCKET", ""),
    ("AVATAR_S3_ENDPOINT", ""),
    ("AVATAR_S3_PREFIX", "avatars/"),
    ("AVATAR_S3_REGION", "eu-central-1"),
    ("AVATAR_S3_SECRET_ACCESS_KEY", ""),
    ("AVATAR_S3_USE_PATH_STYLE", "false"),
    ("AVATAR_STORAGE_DRIVER", "s3"),
    ("AVATAR_STORAGE_PATH", "/srv/app/var/avatars"),
    ("CONFIRMATION_TOKEN_LENGTH", "32"),
    ("COMMIT_SHA", ""),
    ("CORS_ALLOW_ORIGIN", "(?!)"),
    ("EMAIL_CONFIRMATION_RATE_LIMIT_INTERVAL", "1 minute"),
    ("EMAIL_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("FEATURE_FLAGS_OFREP_URL", ""),
    ("FEATURE_FLAGS_TIMEOUT", "200ms"),
    ("FRONTEND_BASE_URL", ""),
    ("GATEWAY_CLIENT_IP_HEADER", "x-forwarded-for"),
    ("GATEWAY_TRUSTED_CIDRS", "127.0.0.1/32"),
    ("GLOBAL_API_ANONYMOUS_RATE_LIMIT_INTERVAL", "1 minute"),
    ("GLOBAL_API_ANONYMOUS_RATE_LIMIT_MAX_REQUESTS", "100"),
    ("GLOBAL_API_AUTHENTICATED_RATE_LIMIT_INTERVAL", "1 minute"),
    ("GLOBAL_API_AUTHENTICATED_RATE_LIMIT_MAX_REQUESTS", "300"),
    ("JWT_AUDIENCE", "vilnacrm-api"),
    ("JWT_ISSUER", "vilnacrm-user-service"),
    ("JWT_PRIVATE_KEY_FILE", "/run/secrets/jwt/private.pem"),
    ("JWT_PUBLIC_KEY_FILE", "/run/secrets/jwt/public.pem"),
    ("JWT_TOKEN_TTL", "3600"),
    ("KAFKA_BOOTSTRAP_SERVERS", "kafka:9092"),
    ("KAFKA_CLIENT_ID", "user-service"),
    ("KAFKA_CONSUMER_GROUP", "user-service"),
    ("KAFKA_DELIVERY_TIMEOUT_MS", "5000"),
    ("KAFKA_EVENTS_TOPIC", "user.events.v1"),
    ("KAFKA_NOTIFICATION_TOPIC", "notifications"),
    ("KAFKA_RETRY_DELAY_MS", "60000"),
    ("KAFKA_SASL_MECHANISM", ""),
    ("KAFKA_SASL_PASSWORD", ""),
    ("KAFKA_SASL_USERNAME", ""),
    ("KAFKA_SECURITY_PROTOCOL", "plaintext"),
    ("KAFKA_SSL_CA_FILE", ""),
    ("MAIL_PAYLOAD_ENCRYPTION_KEY", ""),
    ("MAIL_SENDER", "vilnaCRM@example.com"),
    ("OAUTH_AUTHORIZE_IMPLICIT_CONSENT", "0"),
    ("OAUTH_ENABLE_IMPLICIT_GRANT", "0"),
    ("OAUTH_ENCRYPTION_KEY", ""),
    ("OAUTH_FACEBOOK_CLIENT_ID", ""),
    ("OAUTH_FACEBOOK_CLIENT_SECRET", ""),
    ("OAUTH_FACEBOOK_GRAPH_API_VERSION", "v19.0"),
    ("OAUTH_FACEBOOK_REDIRECT_URI", ""),
    ("OAUTH_GITHUB_CLIENT_ID", ""),
    ("OAUTH_GITHUB_CLIENT_SECRET", ""),
    ("OAUTH_GITHUB_REDIRECT_URI", ""),
    ("OAUTH_GOOGLE_CLIENT_ID", ""),
    ("OAUTH_GOOGLE_CLIENT_SECRET", ""),
    ("OAUTH_GOOGLE_REDIRECT_URI", ""),
    ("OAUTH_PASSPHRASE", ""),
    ("OAUTH_PERSIST_ACCESS_TOKEN", "1"),
    ("OAUTH_PRIVATE_KEY_FILE", "/run/secrets/oauth/private.pem"),
    ("OAUTH_PROVIDER_BASE_URL", ""),
    ("OAUTH_PROVIDER_HTTP_CONNECT_TIMEOUT_MS", "1500"),
    ("OAUTH_PROVIDER_HTTP_MAX_RETRIES", "1"),
    ("OAUTH_PROVIDER_HTTP_TIMEOUT_MS", "5000"),
    ("OAUTH_PUBLIC_KEY_FILE", "/run/secrets/oauth/public.pem"),
    ("OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_INTERVAL", "1 minute"),
    ("OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("OAUTH_SOCIAL_INITIATE_RATE_LIMIT_INTERVAL", "1 minute"),
    ("OAUTH_SOCIAL_INITIATE_RATE_LIMIT_MAX_REQUESTS", "10"),
    (
        "OAUTH_SOCIAL_LINK_REDIRECT_PATH",
        "/settings/social-networks",
    ),
    ("OAUTH_STATE_TTL_SECONDS", "600"),
    ("OAUTH_TOKEN_RATE_LIMIT_INTERVAL", "1 minute"),
    ("OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("OAUTH_TWITTER_CLIENT_ID", ""),
    ("OAUTH_TWITTER_CLIENT_SECRET", ""),
    ("OAUTH_TWITTER_REDIRECT_URI", ""),
    ("OUTBOX_BATCH_SIZE", "100"),
    ("OUTBOX_LEASE_MS", "30000"),
    ("OUTBOX_POLL_INTERVAL_MS", "1000"),
    (
        "WORKER_HEARTBEAT_FILE",
        "/tmp/user-service-worker.heartbeat",
    ),
    ("WORKER_HEARTBEAT_MAX_AGE_SECONDS", "60"),
    ("OUTBOX_PUBLISHED_RETENTION_DAYS", "14"),
    ("UNCONFIRMED_ACCOUNT_TTL", "2592000"),
    ("CONSUMER_MAX_ATTEMPTS", "3"),
    ("CONSUMER_POLL_WAIT_MS", "1000"),
    (
        "PASSKEY_ALLOWED_ORIGINS",
        "http://localhost,https://localhost,http://localhost:8080",
    ),
    ("PASSWORD_HASH_MEMORY_KIB", "19456"),
    ("PASSWORD_HASH_ITERATIONS", "2"),
    ("PASSWORD_HASH_PARALLELISM", "1"),
    ("PASSWORD_HASH_MAX_WAITERS", "0"),
    ("PASSWORD_HASH_MAX_PER_CLIENT", "10"),
    ("PASSWORD_LEGACY_TIMING_FLOOR_MS", "2500"),
    ("PASSKEY_CHALLENGE_TTL_SECONDS", "300"),
    ("PASSKEY_PRODUCTION_MONITORING_READY", "false"),
    ("PASSKEY_PRODUCTION_TRAFFIC_ENABLED", "false"),
    ("PASSKEY_RP_ID", "localhost"),
    ("PASSKEY_RP_NAME", "VilnaCRM User Service"),
    ("PASSKEY_TIMEOUT_SECONDS", "300"),
    ("PASSWORD_RESET_CONFIRM_RATE_LIMIT_INTERVAL", "1 minute"),
    ("PASSWORD_RESET_CONFIRM_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("PASSWORD_RESET_IP_RATE_LIMIT_INTERVAL", "1 hour"),
    ("PASSWORD_RESET_IP_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("PASSWORD_RESET_RATE_LIMIT_INTERVAL", "1 hour"),
    ("PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("PASSWORD_RESET_TOKEN_EXPIRATION_HOURS", "1"),
    ("PASSWORD_RESET_TOKEN_LENGTH", "32"),
    ("PENDING_2FA_TTL_SECONDS", "300"),
    ("PRIVACY_POLICY_VERSIONS", ""),
    ("PROCESSED_MESSAGE_LEASE_SECONDS", "300"),
    ("PROCESSED_MESSAGE_TTL_SECONDS", "604800"),
    ("RECOVERY_CODES_RATE_LIMIT_INTERVAL", "1 minute"),
    ("RECOVERY_CODES_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("REFRESH_TOKEN_GRACE_WINDOW_SECONDS", "60"),
    ("REFRESH_TOKEN_TTL", "P1M"),
    ("REGISTRATION_RATE_LIMIT_INTERVAL", "1 minute"),
    ("REGISTRATION_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("RESEND_CONFIRMATION_RATE_LIMIT_INTERVAL", "1 minute"),
    ("RESEND_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("RESEND_CONFIRMATION_TARGET_RATE_LIMIT_INTERVAL", "1 minute"),
    ("RESEND_CONFIRMATION_TARGET_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("SIGNIN_EMAIL_RATE_LIMIT_INTERVAL", "1 minute"),
    ("SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("SIGNIN_IP_RATE_LIMIT_INTERVAL", "1 minute"),
    ("SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("SIGNIN_LOCKOUT_ACCOUNT_MAX_ATTEMPTS", "100"),
    ("SIGNIN_LOCKOUT_ATTEMPT_WINDOW_SECONDS", "3600"),
    ("SIGNIN_LOCKOUT_MAX_ATTEMPTS", "20"),
    ("SIGNIN_LOCKOUT_SECONDS", "900"),
    ("SIGNOUT_ALL_RATE_LIMIT_INTERVAL", "1 minute"),
    ("SIGNOUT_ALL_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("SIGNOUT_RATE_LIMIT_INTERVAL", "1 minute"),
    ("SIGNOUT_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("SIGNUP_MAIL_DAILY_LIMIT", "200"),
    ("EMAIL_CHANGE_USER_RATE_LIMIT_INTERVAL", "1 day"),
    ("EMAIL_CHANGE_USER_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("SIGNUP_MAIL_IP_RATE_LIMIT_INTERVAL", "1 day"),
    ("SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS", "20"),
    ("SIGNUP_MAIL_RECIPIENT_DAILY_LIMIT", "5"),
    ("SMTP_ENCRYPTION", "none"),
    ("SMTP_HOST", "mailer"),
    ("SMTP_PASSWORD", ""),
    ("SMTP_PORT", "1025"),
    ("SMTP_TIMEOUT", "5s"),
    ("SMTP_USERNAME", ""),
    ("SOCIAL_LINK_START_RATE_LIMIT_INTERVAL", "1 minute"),
    ("SOCIAL_LINK_START_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("SOCIAL_UNLINK_RATE_LIMIT_INTERVAL", "1 minute"),
    ("SOCIAL_UNLINK_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("TWOFA_CONFIRM_RATE_LIMIT_INTERVAL", "1 minute"),
    ("TWOFA_CONFIRM_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("TWOFA_DISABLE_RATE_LIMIT_INTERVAL", "1 minute"),
    ("TWOFA_DISABLE_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("TWOFA_SETUP_RATE_LIMIT_INTERVAL", "1 minute"),
    ("TWOFA_SETUP_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("TWOFA_VERIFICATION_IP_RATE_LIMIT_INTERVAL", "1 minute"),
    ("TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("TWOFA_VERIFICATION_USER_RATE_LIMIT_INTERVAL", "1 minute"),
    ("TWOFA_VERIFICATION_USER_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("TWO_FACTOR_ENCRYPTION_KEY", ""),
    ("TWO_FACTOR_LOCKOUT_MAX_ATTEMPTS", "10"),
    ("TWO_FACTOR_LOCKOUT_SECONDS", "900"),
    ("USER_AVATAR_RATE_LIMIT_INTERVAL", "1 minute"),
    ("USER_AVATAR_RATE_LIMIT_MAX_REQUESTS", "5"),
    ("USER_BATCH_MAX_SIZE", "100"),
    ("USER_CACHE_TTL_SECONDS", "600"),
    ("USER_COLLECTION_RATE_LIMIT_INTERVAL", "1 minute"),
    ("USER_COLLECTION_RATE_LIMIT_MAX_REQUESTS", "30"),
    ("USER_DELETE_RATE_LIMIT_INTERVAL", "1 minute"),
    ("USER_DELETE_RATE_LIMIT_MAX_REQUESTS", "3"),
    ("USER_EMAIL_CACHE_TTL_SECONDS", "300"),
    ("USER_INSERT_BATCH_SIZE", "5000"),
    ("GRAPHQL_MAX_ROOT_MUTATIONS", "10"),
    ("HTTP_MAX_CONNECTIONS", "768"),
    ("USER_UPDATE_RATE_LIMIT_INTERVAL", "1 minute"),
    ("USER_UPDATE_RATE_LIMIT_MAX_REQUESTS", "10"),
    ("VALKEY_COMMAND_TIMEOUT", "250ms"),
    ("VALKEY_CONNECT_TIMEOUT", "500ms"),
    ("VALKEY_LOCKOUT_URL", ""),
    ("VALKEY_SSL_CA_FILE", ""),
    ("VALKEY_URL", "redis://valkey:6379/0"),
];

fn names() -> Vec<&'static str> {
    GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .map(|variable| variable.name)
        .collect()
}

#[test]
fn every_variable_has_the_documented_default() {
    let documented: BTreeSet<_> = EXPECTED_DEFAULTS.iter().map(|(name, _)| *name).collect();
    let catalogued: BTreeSet<_> = names().into_iter().collect();

    assert_eq!(documented, catalogued);
    for (name, expected) in EXPECTED_DEFAULTS {
        assert_eq!(
            find(name).map(|variable| variable.default),
            Some(Fallback::Value(expected)),
            "{name}"
        );
    }
}

#[test]
fn a_name_appears_once() {
    let all = names();
    let unique: BTreeSet<_> = all.iter().collect();

    assert_eq!(all.len(), unique.len());
}

#[test]
fn every_variable_is_described() {
    for variable in GROUPS.iter().flat_map(|group| group.iter()) {
        assert!(!variable.description.is_empty(), "{}", variable.name);
    }
}

#[test]
fn an_unknown_name_is_not_found() {
    assert_eq!(find("NOT_A_VARIABLE"), None);
}
