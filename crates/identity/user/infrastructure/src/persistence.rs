//! PostgreSQL repositories of the user context, one file per table.
//!
//! Every statement is safe behind `PgBouncer` in transaction mode (`make pooler-safety` checks the
//! sources): no session state and no named prepared statement. A guard that decides a race is one
//! conditional write whose affected-row count is the answer.

pub mod account_removal;
pub mod confirmation_tokens;
pub mod confirmations;
pub mod credentials_revocation;
pub mod email_change_requests;
pub mod mail_records;
pub mod notification_queue;
pub mod passkey_challenges;
pub mod passkey_credentials;
pub mod passkey_events;
pub mod passkey_sign_up;
pub mod password_reset_confirmation;
pub mod password_reset_tokens;
pub mod pending_two_factor;
pub mod profile_updates;
pub mod reaper;
pub mod recovery_codes;
pub mod refresh_tokens;
pub mod sessions;
pub mod sign_out;
pub mod signup_mail_quota;
pub mod social_events;
pub mod social_identities;
pub mod social_identity_unlinks;
pub mod two_factor_enrollment;
pub mod two_factor_reset;
pub mod users;
pub mod users_batch;

pub use account_removal::{PgAccountRemover, PgDeletionTransaction};
pub use confirmation_tokens::{PgConfirmationTokens, PgRegistrationStore};
pub use confirmations::PgConfirmationStore;
pub use credentials_revocation::{AccountCredentialsRevoker, CredentialsRevocation};
pub use email_change_requests::{
    EmailChangeRequestsCleanup, PgEmailChangeRequests, PgEmailChangeTokens,
};
pub use mail_records::PgMailRecords;
pub use notification_queue::PgNotificationQueue;
pub use passkey_challenges::PgPasskeyChallenges;
pub use passkey_credentials::{
    PasskeyCredentialsCleanup, PasskeyCredentialsReset, PgPasskeyCredentials,
};
pub use passkey_events::PgPasskeyEvents;
pub use passkey_sign_up::PgPasskeySignUpStore;
pub use password_reset_confirmation::{PgPasswordResetConfirmer, PgResetTransaction};
pub use password_reset_tokens::{
    PasswordResetTokensCleanup, PgPasswordResetStore, PgPasswordResetTokens,
};
pub use profile_updates::PgProfileStore;
pub use recovery_codes::PgTwoFactorStore;
pub use sessions::PgSessionStore;
pub use sign_out::PgSessionSignOut;
pub use signup_mail_quota::{SignupMailLimits, SignupMailQuota};
pub use social_events::PgSocialEvents;
pub use social_identities::{PgSocialIdentities, SocialIdentityCleanup, unlink_all};
pub use social_identity_unlinks::PgSocialUnlinks;
pub use two_factor_enrollment::PgTwoFactorEnrollment;
pub use two_factor_reset::UnconfirmedTwoFactorReset;
pub use users::{PgUserRepository, bump_credentials_epoch};

/// The failure of decoding a column, for `map_err`.
pub(crate) fn decode<E>(error: E) -> sqlx::Error
where
    E: std::error::Error + Send + Sync + 'static,
{
    sqlx::Error::Decode(Box::new(error))
}

#[cfg(test)]
mod tests;
