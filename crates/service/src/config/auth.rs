//! Authentication: token issuer, session and cookie lifetimes, the sign-in lockout and the keys.

use std::time::Duration;

use super::catalogue::{Fallback, group};
use super::read::{self, Parsed, Secret};

/// The key pair of the access tokens, in `ACCEPTED_KEY_CHANGES`.
pub const KEY_JWT: &str = "jwt";
/// The key pair of the OAuth authorization server.
pub const KEY_OAUTH: &str = "oauth";
/// `OAUTH_ENCRYPTION_KEY`.
pub const KEY_OAUTH_ENCRYPTION: &str = "oauth-encryption";
/// `TWO_FACTOR_ENCRYPTION_KEY`.
pub const KEY_TWO_FACTOR_ENCRYPTION: &str = "two-factor-encryption";

group! {
    /// The arguments of the authentication group.
    AuthArgs, AuthSettings, AUTH {
        jwt_issuer: String = "JWT_ISSUER" "jwt-issuer", Fallback::Value("vilnacrm-user-service"), read::non_empty,
            "Issuer claim of every access token";
        jwt_audience: String = "JWT_AUDIENCE" "jwt-audience", Fallback::Value("vilnacrm-api"), read::non_empty,
            "Audience claim of every access token";
        jwt_token_ttl: Duration = "JWT_TOKEN_TTL" "jwt-token-ttl", Fallback::Value("3600"), read::seconds(1..=31_536_000),
            "Seconds a JWT stays valid";
        access_token_ttl: Duration = "AUTH_ACCESS_TOKEN_TTL_SECONDS" "auth-access-token-ttl-seconds", Fallback::Value("900"), read::seconds(1..=86_400),
            "Seconds an access token of a session stays valid";
        standard_session_ttl: Duration = "AUTH_STANDARD_SESSION_TTL_SECONDS" "auth-standard-session-ttl-seconds", Fallback::Value("900"), read::seconds(1..=31_536_000),
            "Seconds a session without remember-me lasts";
        remember_me_session_ttl: Duration = "AUTH_REMEMBER_ME_SESSION_TTL_SECONDS" "auth-remember-me-session-ttl-seconds", Fallback::Value("2592000"), read::seconds(1..=31_536_000),
            "Seconds a remember-me session lasts";
        standard_cookie_max_age: Duration = "AUTH_STANDARD_COOKIE_MAX_AGE" "auth-standard-cookie-max-age", Fallback::Value("900"), read::seconds(1..=31_536_000),
            "Max-Age of the cookie of a session without remember-me";
        remember_me_cookie_max_age: Duration = "AUTH_REMEMBER_ME_COOKIE_MAX_AGE" "auth-remember-me-cookie-max-age", Fallback::Value("2592000"), read::seconds(1..=31_536_000),
            "Max-Age of the cookie of a remember-me session";
        lockout_max_attempts: u32 = "SIGNIN_LOCKOUT_MAX_ATTEMPTS" "signin-lockout-max-attempts", Fallback::Value("20"), read::int(1..=1_000_000),
            "Failed sign-ins inside the window that lock the account";
        lockout_account_max_attempts: u32 = "SIGNIN_LOCKOUT_ACCOUNT_MAX_ATTEMPTS" "signin-lockout-account-max-attempts", Fallback::Value("100"), read::int(1..=1_000_000),
            "Failed sign-ins of one account from every client network together, inside the window, that lock it for everyone";
        lockout_duration: Duration = "SIGNIN_LOCKOUT_SECONDS" "signin-lockout-seconds", Fallback::Value("900"), read::seconds(1..=31_536_000),
            "Seconds a locked account stays locked";
        lockout_attempt_window: Duration = "SIGNIN_LOCKOUT_ATTEMPT_WINDOW_SECONDS" "signin-lockout-attempt-window-seconds", Fallback::Value("3600"), read::seconds(1..=31_536_000),
            "Seconds a failed sign-in counts towards the lockout";
        two_factor_lockout_max_attempts: u32 = "TWO_FACTOR_LOCKOUT_MAX_ATTEMPTS" "two-factor-lockout-max-attempts", Fallback::Value("10"), read::int(1..=1_000_000),
            "Wrong second-factor codes of one account, across its pending sign-ins, step-up checks and disabling of the factor, inside the window, that lock its second factor";
        two_factor_lockout_duration: Duration = "TWO_FACTOR_LOCKOUT_SECONDS" "two-factor-lockout-seconds", Fallback::Value("900"), read::seconds(1..=31_536_000),
            "Seconds a wrong second-factor code counts from the first one, and seconds the second factor of the account stays locked (423 with Retry-After)";
        password_hash_memory_kib: u32 = "PASSWORD_HASH_MEMORY_KIB" "password-hash-memory-kib", Fallback::Value("19456"), read::int(8..=1_048_576),
            "Argon2id memory cost, in KiB, of every new password hash (OWASP: 19456); a hash of other parameters, such as a bcrypt hash of the PHP service, is replaced at the next sign-in";
        password_hash_iterations: u32 = "PASSWORD_HASH_ITERATIONS" "password-hash-iterations", Fallback::Value("2"), read::int(1..=16),
            "Argon2id passes of every new password hash (OWASP: 2 with 19456 KiB)";
        password_hash_parallelism: u32 = "PASSWORD_HASH_PARALLELISM" "password-hash-parallelism", Fallback::Value("1"), read::int(1..=16),
            "Argon2id lanes of every new password hash (OWASP: 1)";
        password_hash_max_waiters: u32 = "PASSWORD_HASH_MAX_WAITERS" "password-hash-max-waiters", Fallback::Value("0"), read::int(0..=1_000_000),
            "Password hashes that may wait for a free CPU before the next one is refused with a 503 and Retry-After; 0 is 64 times the CPUs (about 1.7 s of waiting at the default cost)";
        password_hash_max_per_client: u32 = "PASSWORD_HASH_MAX_PER_CLIENT" "password-hash-max-per-client", Fallback::Value("10"), read::int(1..=1_000_000),
            "Requests of one client address that may hash or check a password or a recovery code at once; the next one is refused with a 503 and Retry-After";
        password_legacy_timing_floor: Duration = "PASSWORD_LEGACY_TIMING_FLOOR_MS" "password-legacy-timing-floor-ms", Fallback::Value("2500"), read::millis(0..=10_000),
            "Milliseconds a refused sign-in takes at least, so that an address without an account (or an account with an Argon2id hash) takes as long as an account that still has a bcrypt hash of the PHP service (about 2.3 s at cost 15); the rest is waited out without a CPU; 0 switches it off once no bcrypt hash is left";
        jwt_private_key_file: String = "JWT_PRIVATE_KEY_FILE" "jwt-private-key-file", Fallback::Value("/run/secrets/jwt/private.pem"), read::non_empty,
            "Path of the mounted PEM private key that signs the access tokens";
        jwt_public_key_file: String = "JWT_PUBLIC_KEY_FILE" "jwt-public-key-file", Fallback::Value("/run/secrets/jwt/public.pem"), read::non_empty,
            "Path of the mounted PEM public key that verifies the access tokens";
        oauth_private_key_file: String = "OAUTH_PRIVATE_KEY_FILE" "oauth-private-key-file", Fallback::Value("/run/secrets/oauth/private.pem"), read::non_empty,
            "Path of the mounted PEM private key of the OAuth authorization server (PHP `OAUTH_PRIVATE_KEY`)";
        oauth_public_key_file: String = "OAUTH_PUBLIC_KEY_FILE" "oauth-public-key-file", Fallback::Value("/run/secrets/oauth/public.pem"), read::non_empty,
            "Path of the mounted PEM public key of the OAuth authorization server (PHP `OAUTH_PUBLIC_KEY`)";
        oauth_passphrase: Secret = "OAUTH_PASSPHRASE" "oauth-passphrase", Fallback::Value(""), read::secret,
            "Passphrase of the OAuth private key; empty when the key has none";
        oauth_encryption_key: Secret = "OAUTH_ENCRYPTION_KEY" "oauth-encryption-key", Fallback::Value(""), read::secret,
            "Key that encrypts authorization codes and refresh tokens; a non-development value is required in prod";
        oauth_enable_implicit_grant: bool = "OAUTH_ENABLE_IMPLICIT_GRANT" "oauth-enable-implicit-grant", Fallback::Value("0"), read::flag,
            "Ignored: the server has no implicit grant; `serve` warns when it is switched on";
        oauth_authorize_implicit_consent: bool = "OAUTH_AUTHORIZE_IMPLICIT_CONSENT" "oauth-authorize-implicit-consent", Fallback::Value("0"), read::flag,
            "Whether the authorization endpoint grants every request of a signed-in user without a consent screen; off refuses them all";
        oauth_persist_access_token: bool = "OAUTH_PERSIST_ACCESS_TOKEN" "oauth-persist-access-token", Fallback::Value("1"), read::flag,
            "Whether issued access tokens are stored";
        two_factor_encryption_key: Secret = "TWO_FACTOR_ENCRYPTION_KEY" "two-factor-encryption-key", Fallback::Value(""), read::secret,
            "Key that encrypts the two-factor secrets; a non-development value is required in prod";
        accepted_key_changes: Vec<String> = "ACCEPTED_KEY_CHANGES" "accepted-key-changes", Fallback::Value(""), key_names,
            "Names of the keys that a planned rotation may change, separated by commas: jwt, oauth, oauth-encryption, two-factor-encryption; another changed key stops the service";
    }
}

/// The names of the keys in a comma-separated list.
fn key_names(value: &str) -> Parsed<Vec<String>> {
    let names = read::list(value);
    let known = [
        KEY_JWT,
        KEY_OAUTH,
        KEY_OAUTH_ENCRYPTION,
        KEY_TWO_FACTOR_ENCRYPTION,
    ];
    if names.iter().all(|name| known.contains(&name.as_str())) {
        Ok(names)
    } else {
        Err(format!("must name only the keys {}", known.join(", ")))
    }
}
