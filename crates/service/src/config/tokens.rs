//! Tokens: lifetimes and lengths of the access, refresh, confirmation and reset tokens.

use std::time::Duration;

use super::catalogue::{Fallback, group};
use super::read;

group! {
    /// The arguments of the token group.
    TokensArgs, TokensSettings, TOKENS {
        access_token_ttl: Duration = "ACCESS_TOKEN_TTL" "access-token-ttl", Fallback::Value("PT1H"), read::iso_duration,
            "ISO 8601 lifetime of an OAuth access token";
        auth_code_ttl: Duration = "AUTH_CODE_TTL" "auth-code-ttl", Fallback::Value("PT10M"), read::iso_duration,
            "ISO 8601 lifetime of an authorization code";
        refresh_token_ttl: Duration = "REFRESH_TOKEN_TTL" "refresh-token-ttl", Fallback::Value("P1M"), read::iso_duration,
            "ISO 8601 lifetime of a refresh token";
        refresh_token_grace_window: Duration = "REFRESH_TOKEN_GRACE_WINDOW_SECONDS" "refresh-token-grace-window-seconds", Fallback::Value("60"), read::seconds(0..=86_400),
            "Seconds in which a rotated refresh token is still accepted";
        pending_two_factor_ttl: Duration = "PENDING_2FA_TTL_SECONDS" "pending-2fa-ttl-seconds", Fallback::Value("300"), read::seconds(1..=86_400),
            "Seconds a sign-in waits for its second factor";
        confirmation_token_length: u32 = "CONFIRMATION_TOKEN_LENGTH" "confirmation-token-length", Fallback::Value("32"), read::int(32..=256),
            "Length of an e-mail confirmation token, at least 32";
        password_reset_token_length: u32 = "PASSWORD_RESET_TOKEN_LENGTH" "password-reset-token-length", Fallback::Value("32"), read::int(32..=256),
            "Length of a password-reset token, at least 32";
        password_reset_token_lifetime: Duration = "PASSWORD_RESET_TOKEN_EXPIRATION_HOURS" "password-reset-token-expiration-hours", Fallback::Value("1"), read::hours(1..=720),
            "Hours a password-reset token stays valid";
        social_state_ttl: Duration = "OAUTH_STATE_TTL_SECONDS" "oauth-state-ttl-seconds", Fallback::Value("600"), read::seconds(1..=86_400),
            "Seconds the state of a social sign-in flow stays valid";
    }
}
