//! PostgreSQL repositories of the user context, one file per table.
//!
//! Every statement is safe behind `PgBouncer` in transaction mode (`make pooler-safety` checks the
//! sources): no session state and no named prepared statement. A guard that decides a race is one
//! conditional write whose affected-row count is the answer.

pub mod account_removal;
pub mod confirmation_tokens;
pub mod passkey_challenges;
pub mod passkey_credentials;
pub mod passkey_sign_up;
pub mod password_reset_confirmation;
pub mod password_reset_tokens;
pub mod pending_two_factor;
pub mod recovery_codes;
pub mod refresh_tokens;
pub mod sessions;
pub mod users;

pub use account_removal::{PgAccountRemover, PgDeletionTransaction};
pub use confirmation_tokens::{PgConfirmationTokens, PgRegistrationStore};
pub use passkey_challenges::PgPasskeyChallenges;
pub use passkey_credentials::{
    PasskeyCredentialsCleanup, PasskeyCredentialsReset, PgPasskeyCredentials,
};
pub use passkey_sign_up::PgPasskeySignUpStore;
pub use password_reset_confirmation::{PgPasswordResetConfirmer, PgResetTransaction};
pub use password_reset_tokens::{
    PasswordResetTokensCleanup, PgPasswordResetStore, PgPasswordResetTokens,
};
pub use recovery_codes::PgTwoFactorStore;
pub use sessions::PgSessionStore;
pub use users::PgUserRepository;
