//! The GraphQL adapters of the user context: one module per operation, and the query object of the
//! `Users` area that merges them.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the `MergedObject` derive of async-graphql expands to a `let mut` followed by an `if`"
)]

pub mod create_user;
pub mod get_user;
pub mod list_users;
pub mod me_user;
pub mod sign_in;
pub mod two_factor;

use async_graphql::MergedObject;

pub use create_user::CreateUserMutation;
pub use get_user::GetUserQuery;
pub use list_users::ListUsersQuery;
pub use me_user::MeUserQuery;
pub use sign_in::SignInMutation;
pub use two_factor::TwoFactorMutation;

/// The query fields of the `Users` area: `user`, `users` and `meUser`.
#[derive(MergedObject, Default)]
pub struct UsersQuery(GetUserQuery, ListUsersQuery, MeUserQuery);

/// The mutation fields of the `Users` area: `createUser`.
#[derive(MergedObject, Default)]
pub struct UsersMutation(CreateUserMutation);

impl std::fmt::Debug for UsersMutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsersMutation").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for UsersQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsersQuery").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
