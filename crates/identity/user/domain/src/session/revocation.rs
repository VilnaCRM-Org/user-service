//! Why a session or a refresh token was revoked.

/// The reason recorded with a revocation. The text is the PHP value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RevocationReason {
    /// The user signed out of every session.
    UserInitiated,
    /// The user signed out of one session.
    Logout,
    /// A password reset was confirmed.
    PasswordReset,
    /// The password was changed or set.
    PasswordChange,
    /// Two-factor authentication was turned on.
    TwoFactorEnabled,
    /// The e-mail address was changed.
    EmailChange,
    /// A rotated refresh token was presented after its grace window.
    GracePeriodExpired,
    /// A rotated refresh token was presented after a later rotation of its session.
    SupersededRotation,
    /// A rotated refresh token was presented a second time inside its grace window.
    DoubleGraceUse,
}

/// The text is not a revocation reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a revocation reason")]
pub struct UnknownRevocationReason {
    /// The rejected text.
    pub value: String,
}

impl RevocationReason {
    /// Every reason.
    pub const ALL: [Self; 9] = [
        Self::UserInitiated,
        Self::Logout,
        Self::PasswordReset,
        Self::PasswordChange,
        Self::TwoFactorEnabled,
        Self::EmailChange,
        Self::GracePeriodExpired,
        Self::SupersededRotation,
        Self::DoubleGraceUse,
    ];

    /// The text that is stored and published.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserInitiated => "user_initiated",
            Self::Logout => "logout",
            Self::PasswordReset => "password_reset",
            Self::PasswordChange => "password_change",
            Self::TwoFactorEnabled => "two_factor_enabled",
            Self::EmailChange => "email_change",
            Self::GracePeriodExpired => "grace_period_expired",
            Self::SupersededRotation => "superseded_rotation",
            Self::DoubleGraceUse => "double_grace_use",
        }
    }

    /// Reads a stored reason.
    ///
    /// # Errors
    ///
    /// Returns [`UnknownRevocationReason`] for any other text.
    pub fn parse(value: &str) -> Result<Self, UnknownRevocationReason> {
        Self::ALL
            .into_iter()
            .find(|reason| reason.as_str() == value)
            .ok_or_else(|| UnknownRevocationReason {
                value: value.to_owned(),
            })
    }
}

#[cfg(test)]
mod tests;
