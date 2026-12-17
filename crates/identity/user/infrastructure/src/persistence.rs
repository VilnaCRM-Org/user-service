//! PostgreSQL repositories of the user context, one file per table.
//!
//! Every statement is safe behind `PgBouncer` in transaction mode (`make pooler-safety` checks the
//! sources): no session state and no named prepared statement. A guard that decides a race is one
//! conditional write whose affected-row count is the answer.

pub mod account_removal;
pub mod confirmation_tokens;
pub mod pending_two_factor;
pub mod recovery_codes;
pub mod refresh_tokens;
pub mod sessions;
pub mod social_identities;
pub mod social_identity_unlinks;
pub mod users;

pub use account_removal::{PgAccountRemover, PgDeletionTransaction};
pub use confirmation_tokens::{PgConfirmationTokens, PgRegistrationStore};
pub use recovery_codes::PgTwoFactorStore;
pub use sessions::PgSessionStore;
pub use social_identities::{PgSocialIdentities, SocialIdentityCleanup};
pub use social_identity_unlinks::PgSocialUnlinks;
pub use users::PgUserRepository;
