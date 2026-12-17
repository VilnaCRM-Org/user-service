//! Reads the user the access token belongs to (`AuthenticatedUserQueryResolver`).
//!
//! The identity comes from the token and never from an argument; the answer is `None` when the
//! account of a still valid token is gone.

use shared_domain::{Query, QueryHandler};
use user_domain::access_token::Principal;

use crate::error::UserReadError;
use crate::query::get_user::{UserReader, UserView};

/// Reads the account of the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeUser {
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
}

impl Query for MeUser {
    type Output = Option<UserView>;
    type Error = UserReadError;
    const NAME: &'static str = "MeUser";
}

/// Handles [`MeUser`].
#[derive(Debug, Clone)]
pub struct MeUserHandler {
    reader: UserReader,
}

impl MeUserHandler {
    /// The handler over `reader`.
    #[must_use]
    pub const fn new(reader: UserReader) -> Self {
        Self { reader }
    }
}

#[async_trait::async_trait]
impl QueryHandler<MeUser> for MeUserHandler {
    async fn handle(&self, query: MeUser) -> Result<Option<UserView>, UserReadError> {
        self.reader.own(query.caller.as_ref()).await
    }
}

#[cfg(test)]
mod tests;
