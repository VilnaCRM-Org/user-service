//! The GraphQL adapters of the user context: one module per operation, and the query object of the
//! `Users` area that merges them.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the `MergedObject` derive of async-graphql expands to a `let mut` followed by an `if`"
)]

pub mod confirm_password_reset;
pub mod create_user;
pub mod delete_user;
pub mod get_user;
pub mod list_users;
pub mod me_user;
pub mod passkey_registration;
pub mod passkey_sign_up;
pub mod request_password_reset;
pub mod sign_in;

use async_graphql::MergedObject;

pub use confirm_password_reset::ConfirmPasswordResetMutation;
pub use create_user::CreateUserMutation;
pub use delete_user::DeleteUserMutation;
pub use get_user::GetUserQuery;
pub use list_users::ListUsersQuery;
pub use me_user::MeUserQuery;
pub use passkey_registration::PasskeyRegistrationMutation;
pub use passkey_sign_up::PasskeySignUpMutation;
pub use request_password_reset::RequestPasswordResetMutation;
pub use sign_in::SignInMutation;

/// The query fields of the `Users` area: `user`, `users` and `meUser`.
#[derive(MergedObject, Default)]
pub struct UsersQuery(GetUserQuery, ListUsersQuery, MeUserQuery);

/// The mutation fields of the `Users` area: `createUser` and `deleteUser`.
#[derive(MergedObject, Default)]
pub struct UsersMutation(CreateUserMutation, DeleteUserMutation);

/// The mutation fields of the `Reset` area: `requestPasswordResetUser` and
/// `confirmPasswordResetUser`.
#[derive(MergedObject, Default)]
pub struct ResetMutation(RequestPasswordResetMutation, ConfirmPasswordResetMutation);

impl std::fmt::Debug for ResetMutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResetMutation").finish_non_exhaustive()
    }
}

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
