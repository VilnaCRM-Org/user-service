//! The link between a provider account and a user, the record of an unlink, and their ports.
//!
//! A provider account belongs to at most one user, and a user has at most one account per
//! provider; the store enforces both with unique constraints and names the one that was hit. When
//! a user unlinks an account, a tombstone is kept so that a later sign-in with that provider
//! account does not silently attach it to the same user again.

use std::time::SystemTime;

use shared_domain::{Classified, ErrorClass};

use super::provider::SocialProvider;

/// A provider account linked to a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialIdentity {
    /// The identifier of the link (a UUID in text form).
    pub id: String,
    /// The provider.
    pub provider: SocialProvider,
    /// The identifier of the account at the provider; it never leaves the service.
    pub provider_id: String,
    /// The user that owns the link.
    pub user_id: String,
    /// When the link was made.
    pub created_at: SystemTime,
    /// When the link was last used to sign in.
    pub last_used_at: SystemTime,
}

impl SocialIdentity {
    /// A new link; its last use is its creation.
    #[must_use]
    pub const fn new(
        id: String,
        provider: SocialProvider,
        provider_id: String,
        user_id: String,
        created_at: SystemTime,
    ) -> Self {
        Self {
            id,
            provider,
            provider_id,
            user_id,
            created_at,
            last_used_at: created_at,
        }
    }

    /// Records a sign-in with the link at `now`.
    pub const fn touch_last_used(&mut self, now: SystemTime) {
        self.last_used_at = now;
    }
}

/// The record that a user unlinked a provider account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkedSocialIdentity {
    /// The identifier of the record.
    pub id: String,
    /// The provider.
    pub provider: SocialProvider,
    /// The identifier of the account at the provider.
    pub provider_id: String,
    /// The user that unlinked the account.
    pub user_id: String,
    /// When the account was unlinked.
    pub unlinked_at: SystemTime,
}

/// What has to be unchanged on the account for a link to be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkGuard<'a> {
    /// The password hash: a link that a signed-in user asked for, or one that is put back, must
    /// not outlive a password reset.
    Password(&'a str),
    /// The address: a link made because the provider verified the same address is wrong once the
    /// account has another one. A password reset alone proves control of that address too.
    Address(&'a str),
}

/// Why a link or an unlink was refused or failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SocialIdentityError {
    /// The user has this provider linked already.
    #[error("The user already has this provider linked")]
    ProviderAlreadyLinked,
    /// The provider account belongs to a user already.
    #[error("The provider account is already linked to a user")]
    ProviderAccountAlreadyLinked,
    /// The link is gone: a concurrent unlink won.
    #[error("The provider is not linked to the user")]
    NotFound,
    /// The store cannot answer.
    #[error("the social identity store is unavailable")]
    Unavailable,
}

impl SocialIdentityError {
    /// The stable `errorCode` of the refusal.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ProviderAlreadyLinked => "PROVIDER_ALREADY_LINKED",
            Self::ProviderAccountAlreadyLinked => "PROVIDER_ACCOUNT_ALREADY_LINKED",
            Self::NotFound => "SOCIAL_IDENTITY_NOT_FOUND",
            Self::Unavailable => "SOCIAL_IDENTITY_UNAVAILABLE",
        }
    }

    /// The translation key of the message.
    #[must_use]
    pub const fn translation_template(self) -> &'static str {
        match self {
            Self::ProviderAlreadyLinked => "error.provider-already-linked",
            Self::ProviderAccountAlreadyLinked => "error.provider-account-already-linked",
            Self::NotFound => "error.social-identity-not-found",
            Self::Unavailable => "error.social-identity-unavailable",
        }
    }
}

impl Classified for SocialIdentityError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::ProviderAlreadyLinked | Self::ProviderAccountAlreadyLinked => {
                ErrorClass::Conflict
            }
            Self::NotFound => ErrorClass::NotFound,
            Self::Unavailable => ErrorClass::Transient,
        }
    }
}

/// The linked provider accounts.
#[async_trait::async_trait]
pub trait SocialIdentityRepository: std::fmt::Debug + Send + Sync {
    /// Stores a new link.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::ProviderAccountAlreadyLinked`] when the provider account is linked,
    /// [`SocialIdentityError::ProviderAlreadyLinked`] when the user has the provider,
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn insert(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError>;

    /// Stores a new link, and deletes the record `forgotten` of an earlier unlink with it, only
    /// while the account still has what `guard` names, in one transaction that keeps a change of
    /// the account waiting. Answers `false`, and stores nothing, when it differs or the account is
    /// gone.
    ///
    /// # Errors
    ///
    /// The errors of [`insert`](Self::insert).
    async fn link_if_unchanged(
        &self,
        identity: &SocialIdentity,
        forgotten: Option<&UnlinkedSocialIdentity>,
        guard: LinkGuard<'_>,
    ) -> Result<bool, SocialIdentityError>;

    /// Records a sign-in with the link `id` at `at`, and answers whether the link is still there.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn touch_last_used(&self, id: &str, at: SystemTime) -> Result<bool, SocialIdentityError>;

    /// The link of a provider account.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn find_by_account(
        &self,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError>;

    /// The link of a user for a provider.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn find_by_user_and_provider(
        &self,
        user_id: &str,
        provider: SocialProvider,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError>;

    /// The links of a user, the oldest first.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn find_by_user(&self, user_id: &str)
    -> Result<Vec<SocialIdentity>, SocialIdentityError>;

    /// Removes a link; the removal is committed when this returns.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn delete(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError>;

    /// In one transaction: stores the record of the unlink (a record that exists is kept) and
    /// removes the link, so no sign-in can attach the account again between the two writes. Of any
    /// number of parallel unlinks of one link exactly one wins.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::NotFound`] when the link is gone already,
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn remove_and_record_unlink(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
    ) -> Result<(), SocialIdentityError>;

    /// In one transaction: stores the link and deletes the record of an earlier unlink, so a crash
    /// can never leave a stale record behind. It undoes
    /// [`remove_and_record_unlink`](Self::remove_and_record_unlink) and also serves an explicit
    /// re-link.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::ProviderAccountAlreadyLinked`],
    /// [`SocialIdentityError::ProviderAlreadyLinked`] and [`SocialIdentityError::Unavailable`] as
    /// [`insert`](Self::insert) does.
    async fn save_and_forget_unlink(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
    ) -> Result<(), SocialIdentityError>;
}

/// The records of unlinks.
#[async_trait::async_trait]
pub trait SocialUnlinkRepository: std::fmt::Debug + Send + Sync {
    /// Stores the record. A record that exists for the same user and provider account is kept and
    /// the new one is discarded without error, so the stored time is the one of the first unlink.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn save(&self, record: &UnlinkedSocialIdentity) -> Result<(), SocialIdentityError>;

    /// The record of the unlink of a provider account by a user.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn find(
        &self,
        user_id: &str,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<UnlinkedSocialIdentity>, SocialIdentityError>;

    /// Removes the record.
    ///
    /// # Errors
    ///
    /// [`SocialIdentityError::Unavailable`] when the store fails.
    async fn delete(&self, record: &UnlinkedSocialIdentity) -> Result<(), SocialIdentityError>;
}

#[cfg(test)]
mod tests;
