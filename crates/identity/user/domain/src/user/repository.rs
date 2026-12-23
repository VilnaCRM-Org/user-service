//! The port of the user store.
//!
//! The infrastructure layer implements it over PostgreSQL and wraps it in a read cache. A lookup
//! never fails for a malformed identifier: it answers "not found", as the PHP repository did.

use shared_domain::Uuid;
use shared_domain::{Classified, ErrorClass};

use super::User;

/// A user could not be stored or read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UserRepositoryError {
    /// Another account already owns the address, compared in its normalised form.
    #[error("Email \"{email}\" is already registered")]
    DuplicateEmail {
        /// The address that was refused, as the caller wrote it.
        email: String,
    },
    /// The store could not answer.
    #[error("the user store is unavailable")]
    Unavailable,
}

impl UserRepositoryError {
    /// The stable, machine-readable code of [`UserRepositoryError::DuplicateEmail`].
    pub const DUPLICATE_EMAIL_CODE: &'static str = "EMAIL_ALREADY_REGISTERED";

    /// The translation template of [`UserRepositoryError::DuplicateEmail`].
    pub const DUPLICATE_EMAIL_TRANSLATION_TEMPLATE: &'static str = "email.not.unique";
}

impl Classified for UserRepositoryError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::DuplicateEmail { .. } => ErrorClass::Conflict,
            Self::Unavailable => ErrorClass::Transient,
        }
    }
}

/// What a store reports about a write, so that a cache can forget every key of the user.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedUser {
    /// The address the stored row had before the write; `None` for a new user.
    pub previous_email: Option<String>,
}

/// The one aspect of a stored user that [`UserRepository::update_column`] writes, so that a copy of
/// the user read earlier never writes back the columns that changed since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserColumn<'a> {
    /// The avatar key.
    AvatarKey,
    /// The password hash, replaced only while the stored one is still `replacing`: a hash that a
    /// reset or a change wrote in the meantime stays.
    PasswordHash {
        /// The hash the user was read with.
        replacing: &'a str,
    },
    /// The sealed two-factor secret, while two-factor authentication is still off.
    TwoFactorSecret,
}

/// What identifies an account to the credentials of other contexts, which name it by its address:
/// which account holds the address, and how often its credentials were ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountState {
    /// The identifier of the account.
    pub id: Uuid,
    /// How many changes have ended every credential of the account.
    pub credentials_epoch: i64,
}

/// The account behind an address, read from the store and never from a cache.
#[async_trait::async_trait]
pub trait AccountPresence: std::fmt::Debug + Send + Sync {
    /// The account with exactly the address `email`, as last committed.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn account(&self, email: &str) -> Result<Option<AccountState>, UserRepositoryError>;

    /// Like [`AccountPresence::account`], but waits for a change of the account that has not
    /// committed yet and answers what it left behind: nothing after a removal.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn settled_account(
        &self,
        email: &str,
    ) -> Result<Option<AccountState>, UserRepositoryError>;
}

/// Stores and finds users.
#[async_trait::async_trait]
pub trait UserRepository: std::fmt::Debug + Send + Sync {
    /// Inserts the user, or replaces the stored row of the same identifier.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::DuplicateEmail`] when another user owns the normalised address,
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError>;

    /// Writes one column of the stored user and no other, from the value `user` holds. A user that
    /// was removed in the meantime is not stored again.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn update_column(
        &self,
        user: &User,
        column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError>;

    /// Removes the user.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError>;

    /// The user with identifier `id`; a text that is not a UUID finds nobody.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError>;

    /// The user whose address is exactly `email`.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError>;

    /// The users whose normalised address equals the normalised `email`.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn find_by_email_case_insensitive(
        &self,
        email: &str,
    ) -> Result<Vec<User>, UserRepositoryError>;

    /// The users whose normalised address equals the normalised form of any of `emails`.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn find_by_emails(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError>;
}

#[cfg(test)]
mod tests;
