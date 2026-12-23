//! The events of the `auth_audit` channel and the port that writes them.
//!
//! An event carries only what the allow-list names: its kind, the subject, the session, the
//! client address and a fixed reason. A password, token, code, secret or e-mail has no place to
//! go; an account that does not exist is identified by the e-mail itself, which the writer turns
//! into a salted hash before anything is written.

use std::net::IpAddr;

use crate::email::NormalizedEmail;
use crate::value_object::uuid::Uuid;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditKind {
    /// A sign-in succeeded.
    SigninSuccess,
    /// A sign-in failed.
    SigninFailure,
    /// An account was locked after too many failures.
    Lockout,
    /// A refresh token was exchanged.
    TokenRefresh,
    /// A superseded refresh token was presented again.
    TokenRefreshReuse,
    /// A second factor was accepted.
    TwoFactorSuccess,
    /// A second factor was refused.
    TwoFactorFailure,
    /// A recovery code was used.
    RecoveryCodeUsed,
    /// A password reset was requested.
    PasswordResetRequested,
    /// A password reset was completed.
    PasswordResetCompleted,
    /// A session was revoked.
    SessionRevoked,
    /// A passkey was added to an account.
    PasskeyRegistered,
    /// A passkey was removed from an account.
    PasskeyRemoved,
    /// A change of an account was refused because the caller may not make it.
    AccountChangeRefused,
}

impl AuditKind {
    /// The event name on the channel.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SigninSuccess => "auth.signin.success",
            Self::SigninFailure => "auth.signin.failure",
            Self::Lockout => "auth.lockout",
            Self::TokenRefresh => "auth.token.refresh",
            Self::TokenRefreshReuse => "auth.token.refresh.reuse",
            Self::TwoFactorSuccess => "auth.2fa.success",
            Self::TwoFactorFailure => "auth.2fa.failure",
            Self::RecoveryCodeUsed => "auth.recovery_code.used",
            Self::PasswordResetRequested => "auth.password_reset.requested",
            Self::PasswordResetCompleted => "auth.password_reset.completed",
            Self::SessionRevoked => "auth.session.revoked",
            Self::PasskeyRegistered => "auth.passkey.registered",
            Self::PasskeyRemoved => "auth.passkey.removed",
            Self::AccountChangeRefused => "auth.account.change_refused",
        }
    }
}

/// Who the event is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditSubject {
    /// An account that exists.
    User(Uuid),
    /// An account that does not exist, known only by the e-mail that was presented.
    UnknownAccount(NormalizedEmail),
    /// Nobody could be identified.
    Anonymous,
}

/// One line of the audit channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEvent {
    /// What happened.
    pub kind: AuditKind,
    /// Who it is about.
    pub subject: AuditSubject,
    /// The session involved, if any.
    pub session_id: Option<Uuid>,
    /// The address of the client, if known.
    pub client_ip: Option<IpAddr>,
    /// A fixed reason such as `invalid_credentials`; a `'static` text cannot carry user input.
    pub reason: Option<&'static str>,
}

impl AuditEvent {
    /// An event of `kind` about `subject`, without session, address or reason.
    #[must_use]
    pub const fn new(kind: AuditKind, subject: AuditSubject) -> Self {
        Self {
            kind,
            subject,
            session_id: None,
            client_ip: None,
            reason: None,
        }
    }

    /// The same event for `session_id`.
    #[must_use]
    pub const fn with_session(mut self, session_id: Uuid) -> Self {
        self.session_id = Some(session_id);
        self
    }

    /// The same event from `client_ip`.
    #[must_use]
    pub const fn with_client_ip(mut self, client_ip: IpAddr) -> Self {
        self.client_ip = Some(client_ip);
        self
    }

    /// The same event with `reason`.
    #[must_use]
    pub const fn with_reason(mut self, reason: &'static str) -> Self {
        self.reason = Some(reason);
        self
    }
}

/// Writes the events of the audit channel.
///
/// Writing never fails and never blocks the request that caused the event.
pub trait AuditLog: std::fmt::Debug + Send + Sync {
    /// Writes `event` to the channel.
    fn record(&self, event: &AuditEvent);
}

/// Writes nothing; the default of a component that is not wired to the channel.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAudit;

impl AuditLog for NoAudit {
    fn record(&self, _event: &AuditEvent) {}
}

#[cfg(test)]
mod tests;
