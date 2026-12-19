//! Lists the users the caller may see: the caller's own record and nobody else's
//! (`UserCollectionProvider`), so that no signed-in user can enumerate the accounts.

use shared_domain::{Query, QueryHandler};
use user_domain::access_token::Principal;

use crate::error::UserReadError;
use crate::query::get_user::{UserReader, UserView};

/// Lists the records of the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListUsers {
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
}

impl Query for ListUsers {
    type Output = Vec<UserView>;
    type Error = UserReadError;
    const NAME: &'static str = "ListUsers";
}

/// Handles [`ListUsers`]; the pages are cut by the adapters from the whole list.
#[derive(Debug, Clone)]
pub struct ListUsersHandler {
    reader: UserReader,
}

impl ListUsersHandler {
    /// The handler over `reader`.
    #[must_use]
    pub const fn new(reader: UserReader) -> Self {
        Self { reader }
    }
}

#[async_trait::async_trait]
impl QueryHandler<ListUsers> for ListUsersHandler {
    async fn handle(&self, query: ListUsers) -> Result<Vec<UserView>, UserReadError> {
        let own = self.reader.own(query.caller.as_ref()).await?;
        Ok(own.into_iter().collect())
    }
}

#[cfg(test)]
mod tests;
