//! The GraphQL adapters of the user context: one module per operation, and the query object of the
//! `Users` area that merges them.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the `MergedObject` derive of async-graphql expands to a `let mut` followed by an `if`"
)]

pub mod cancel_email_change;
pub mod complete_two_factor;
pub mod confirm_email_change;
pub mod confirm_user;
pub mod create_user;
pub mod delete_user;
pub mod email_change;
pub mod get_user;
pub mod list_users;
pub mod me_user;
pub mod refresh_token;
pub mod request_password_reset;
pub mod resend_confirmation;
pub mod set_password;
pub mod sign_in;
pub mod social_identities;
pub mod social_unlink;
pub mod two_factor;
pub mod update_user;

use async_graphql::MergedObject;

pub use cancel_email_change::CancelEmailChangeMutation;
pub use complete_two_factor::CompleteTwoFactorMutation;
pub use confirm_email_change::ConfirmEmailChangeMutation;
pub use confirm_user::ConfirmUserMutation;
pub use create_user::CreateUserMutation;
pub use delete_user::DeleteUserMutation;
pub use get_user::GetUserQuery;
pub use list_users::ListUsersQuery;
pub use me_user::MeUserQuery;
pub use refresh_token::RefreshTokenMutation;
pub use request_password_reset::RequestPasswordResetMutation;
pub use resend_confirmation::ResendEmailToUserMutation;
pub use set_password::SetPasswordMutation;
pub use sign_in::SignInMutation;
pub use social_identities::SocialIdentityQuery;
pub use social_unlink::SocialUnlinkMutation;
pub use two_factor::TwoFactorMutation;
pub use update_user::UpdateUserMutation;

/// The query fields of the `Users` area: `user`, `users` and `meUser`.
#[derive(MergedObject, Default)]
pub struct UsersQuery(GetUserQuery, ListUsersQuery, MeUserQuery);

/// The mutation fields of the `Users` area: `createUser`, `deleteUser`, `confirmUser` and
/// `resendEmailToUser`.
#[derive(MergedObject, Default)]
pub struct UsersMutation(
    CreateUserMutation,
    DeleteUserMutation,
    ConfirmUserMutation,
    ResendEmailToUserMutation,
);

/// The mutation fields of the `Auth` area: `signInUser`, `completeTwoFactorUser` and
/// `refreshTokenUser`.
#[derive(MergedObject, Default)]
pub struct AuthMutation(
    SignInMutation,
    CompleteTwoFactorMutation,
    RefreshTokenMutation,
);

impl std::fmt::Debug for AuthMutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthMutation").finish_non_exhaustive()
    }
}

/// The mutation fields of the `Profile` area: `updateUser`, `setPasswordUser`,
/// `confirmEmailChangeUser` and `cancelEmailChangeUser`.
#[derive(MergedObject, Default)]
pub struct ProfileMutation(
    UpdateUserMutation,
    SetPasswordMutation,
    ConfirmEmailChangeMutation,
    CancelEmailChangeMutation,
);

impl std::fmt::Debug for ProfileMutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileMutation").finish_non_exhaustive()
    }
}

/// The mutation fields of the `Reset` area: `requestPasswordResetUser`.
#[derive(MergedObject, Default)]
pub struct ResetMutation(RequestPasswordResetMutation);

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
