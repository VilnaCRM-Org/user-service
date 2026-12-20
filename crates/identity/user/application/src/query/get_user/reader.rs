//! The reads that the three user queries share.

use std::sync::Arc;

use user_domain::access_token::Principal;
use user_domain::user::UserRepository;

use super::access::{owns, user_role};
use super::request_user::RequestUser;
use super::view::{AvatarUrls, UserView};
use crate::error::UserReadError;

/// Reads users from the repository and applies the access rules.
#[derive(Debug, Clone)]
pub struct UserReader {
    users: Arc<dyn UserRepository>,
    avatars: AvatarUrls,
}

impl UserReader {
    /// The reader over `users`; `avatars` builds the avatar URLs.
    #[must_use]
    pub fn new(users: Arc<dyn UserRepository>, avatars: AvatarUrls) -> Self {
        Self { users, avatars }
    }

    /// The user `id`, for the owner only.
    ///
    /// # Errors
    ///
    /// [`UserReadError::Forbidden`] for a caller without `ROLE_USER` or, when the user exists, for
    /// another user; [`UserReadError::NotFound`] when nobody has the identifier;
    /// [`UserReadError::Unavailable`] when the store fails.
    pub async fn item(
        &self,
        id: &str,
        caller: Option<&Principal>,
    ) -> Result<UserView, UserReadError> {
        user_role(caller).ok_or(UserReadError::Forbidden)?;
        let user = self
            .users
            .find_by_id(id)
            .await
            .map_err(UserReadError::Unavailable)?
            .ok_or(UserReadError::NotFound)?;
        if owns(caller, &user) {
            Ok(UserView::of(&user, caller, &self.avatars))
        } else {
            Err(UserReadError::Forbidden)
        }
    }

    /// The record of the caller, or `None` when the account no longer exists.
    ///
    /// An authenticated request has the account that its session gate loaded; it is used instead
    /// of a second read of the same row.
    ///
    /// # Errors
    ///
    /// [`UserReadError::Forbidden`] for a caller without `ROLE_USER`;
    /// [`UserReadError::Unavailable`] when the store fails.
    pub async fn own(&self, caller: Option<&Principal>) -> Result<Option<UserView>, UserReadError> {
        let principal = user_role(caller).ok_or(UserReadError::Forbidden)?;
        if let Some(user) = RequestUser::loaded_for(principal.subject()) {
            return Ok(Some(UserView::of(&user, caller, &self.avatars)));
        }
        let found = self
            .users
            .find_by_id(principal.subject())
            .await
            .map_err(UserReadError::Unavailable)?;
        Ok(found.map(|user| UserView::of(&user, caller, &self.avatars)))
    }
}

#[cfg(test)]
mod tests;
