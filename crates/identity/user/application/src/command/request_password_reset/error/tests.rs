use user_domain::password_reset::{LimiterUnavailable, PasswordResetStoreError};
use user_domain::user::UserRepositoryError;

use super::RequestPasswordResetError;

#[test]
fn the_rate_limit_keeps_the_php_text_code_and_template() {
    assert_eq!(
        RequestPasswordResetError::RateLimited.to_string(),
        "Password reset rate limit exceeded. Please try again later."
    );
    assert_eq!(
        RequestPasswordResetError::RATE_LIMITED_CODE,
        "PASSWORD_RESET_RATE_LIMITED"
    );
    assert_eq!(
        RequestPasswordResetError::RATE_LIMITED_TEMPLATE,
        "error.password-reset-rate-limit-exceeded"
    );
}

#[test]
fn the_ports_failures_convert_into_their_variant() {
    assert_eq!(
        RequestPasswordResetError::from(LimiterUnavailable),
        RequestPasswordResetError::Limiter(LimiterUnavailable)
    );
    assert_eq!(
        RequestPasswordResetError::from(UserRepositoryError::Unavailable),
        RequestPasswordResetError::Users(UserRepositoryError::Unavailable)
    );
    assert_eq!(
        RequestPasswordResetError::from(PasswordResetStoreError),
        RequestPasswordResetError::Store(PasswordResetStoreError)
    );
}
