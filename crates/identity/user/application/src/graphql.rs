//! The GraphQL adapters of the user context.
//!
//! There is one module per feature: some hold several fields, `input` holds the shared input macro
//! and `email_change` what its two mutations share. The query object of the `Users` area merges them.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the `MergedObject` derive of async-graphql expands to a `let mut` followed by an `if`"
)]

pub mod cancel_email_change;
pub mod complete_two_factor;
pub mod confirm_email_change;
pub mod confirm_password_reset;
pub mod confirm_user;
pub mod create_user;
pub mod delete_user;
pub mod email_change;
pub mod get_user;
pub(crate) mod input;
pub mod list_users;
pub mod me_user;
pub mod passkey_registration;
pub mod passkey_sign_in;
pub mod passkey_sign_up;
pub mod refresh_token;
pub mod remove_avatar;
pub mod request_password_reset;
pub mod resend_confirmation;
pub mod set_password;
pub mod sign_in;
pub mod sign_out;
pub mod sign_out_all;
pub mod social_identities;
pub mod social_unlink;
pub mod two_factor;
pub mod update_user;

use async_graphql::MergedObject;

pub use cancel_email_change::CancelEmailChangeMutation;
pub use complete_two_factor::CompleteTwoFactorMutation;
pub use confirm_email_change::ConfirmEmailChangeMutation;
pub use confirm_password_reset::ConfirmPasswordResetMutation;
pub use confirm_user::ConfirmUserMutation;
pub use create_user::CreateUserMutation;
pub use delete_user::DeleteUserMutation;
pub use get_user::GetUserQuery;
pub use list_users::ListUsersQuery;
pub use me_user::MeUserQuery;
pub use passkey_registration::PasskeyRegistrationMutation;
pub use passkey_sign_in::PasskeySignInMutation;
pub use passkey_sign_up::PasskeySignUpMutation;
pub use refresh_token::RefreshTokenMutation;
pub use remove_avatar::RemoveAvatarMutation;
pub use request_password_reset::RequestPasswordResetMutation;
pub use resend_confirmation::ResendEmailToUserMutation;
pub use set_password::SetPasswordMutation;
pub use sign_in::SignInMutation;
pub use sign_out::SignOutMutation;
pub use sign_out_all::SignOutAllMutation;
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

/// The mutation fields of the `Auth` area: `signInUser`, `completeTwoFactorUser`,
/// `refreshTokenUser`, `signOutUser` and `signOutAllUser`.
#[derive(MergedObject, Default)]
pub struct AuthMutation(
    SignInMutation,
    CompleteTwoFactorMutation,
    RefreshTokenMutation,
    SignOutMutation,
    SignOutAllMutation,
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

/// The mutation fields of the `Passkeys` area: the sign-up and the sign-in with a passkey.
#[derive(MergedObject, Default)]
pub struct PasskeysMutation(PasskeySignUpMutation, PasskeySignInMutation);

impl std::fmt::Debug for PasskeysMutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeysMutation").finish_non_exhaustive()
    }
}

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
