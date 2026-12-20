//! Reads one user by identifier, with the access rules of the PHP `User` resource.
//!
//! The item operation is granted to `ROLE_USER` and to the owner of the record only
//! (`is_granted('ROLE_USER') and object.getId() == user.getId().__toString()`). The record is read
//! first, so a missing user is a 404 for any signed-in caller and another user's record a 403.

pub mod access;
pub mod reader;
pub mod request_user;
pub mod view;

use shared_domain::{Query, QueryHandler};
use user_domain::access_token::Principal;

pub use reader::UserReader;
pub use request_user::RequestUser;
pub use view::{AvatarUrls, UserView};

use crate::error::UserReadError;

/// Reads the user `id` for `caller`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetUser {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
}

impl Query for GetUser {
    type Output = UserView;
    type Error = UserReadError;
    const NAME: &'static str = "GetUser";
}

/// Handles [`GetUser`].
#[derive(Debug, Clone)]
pub struct GetUserHandler {
    reader: UserReader,
}

impl GetUserHandler {
    /// The handler over `reader`.
    #[must_use]
    pub const fn new(reader: UserReader) -> Self {
        Self { reader }
    }
}

#[async_trait::async_trait]
impl QueryHandler<GetUser> for GetUserHandler {
    async fn handle(&self, query: GetUser) -> Result<UserView, UserReadError> {
        self.reader.item(&query.id, query.caller.as_ref()).await
    }
}

#[cfg(test)]
mod tests;
