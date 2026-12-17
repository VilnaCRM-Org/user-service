//! The GraphQL adapters of the user context: one module per operation, and the query object of the
//! `Users` area that merges them.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the `MergedObject` derive of async-graphql expands to a `let mut` followed by an `if`"
)]

pub mod create_user;
pub mod delete_user;
pub mod get_user;
pub mod list_users;
pub mod me_user;
pub mod remove_avatar;
pub mod sign_in;

use async_graphql::MergedObject;

pub use create_user::CreateUserMutation;
pub use delete_user::DeleteUserMutation;
pub use get_user::GetUserQuery;
pub use list_users::ListUsersQuery;
pub use me_user::MeUserQuery;
pub use remove_avatar::RemoveAvatarMutation;
pub use sign_in::SignInMutation;

/// The query fields of the `Users` area: `user`, `users` and `meUser`.
#[derive(MergedObject, Default)]
pub struct UsersQuery(GetUserQuery, ListUsersQuery, MeUserQuery);

/// The mutation fields of the `Users` area: `createUser` and `deleteUser`.
#[derive(MergedObject, Default)]
pub struct UsersMutation(CreateUserMutation, DeleteUserMutation);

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
