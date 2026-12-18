//! One query object and one mutation object per feature area, merged into the roots of the schema.
//!
//! A feature story replaces the placeholder of its area with its own object by a single line
//! (`pub type <Area>Query = <crate>::graphql::<Area>Query;`) and leaves the other areas as they are.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the `MergedObject` derive of async-graphql expands to a `let mut` followed by an `if`"
)]

use async_graphql::{EmptyMutation, MergedObject};

/// What an area contributes until its story fills it: an object without fields, which merges into
/// the root and adds nothing.
pub type Placeholder = EmptyMutation;

/// Query object of the `Auth` area.
pub type AuthQuery = Placeholder;
/// Mutation object of the `Auth` area.
pub type AuthMutation = user_application::graphql::AuthMutation;
/// Query object of the `Users` area.
pub type UsersQuery = user_application::graphql::UsersQuery;
/// Mutation object of the `Users` area.
pub type UsersMutation = user_application::graphql::UsersMutation;
/// Query object of the `TwoFactor` area.
pub type TwoFactorQuery = Placeholder;
/// Mutation object of the `TwoFactor` area.
pub type TwoFactorMutation = user_application::graphql::TwoFactorMutation;
/// Query object of the `Profile` area.
pub type ProfileQuery = Placeholder;
/// Mutation object of the `Profile` area.
pub type ProfileMutation = user_application::graphql::ProfileMutation;
/// Query object of the `Reset` area.
pub type ResetQuery = Placeholder;
/// Mutation object of the `Reset` area.
pub type ResetMutation = user_application::graphql::ResetMutation;
/// Query object of the `Passkeys` area.
pub type PasskeysQuery = Placeholder;
/// Mutation object of the `Passkeys` area.
pub type PasskeysMutation = user_application::graphql::PasskeysMutation;
/// Mutation object of the passkey registration of signed-in users, part of the `Passkeys` area.
pub type PasskeyRegistrationMutation = user_application::graphql::PasskeyRegistrationMutation;
/// Query object of the `Social` area.
pub type SocialQuery = user_application::graphql::SocialIdentityQuery;
/// Mutation object of the `Social` area.
pub type SocialMutation = user_application::graphql::SocialUnlinkMutation;
/// Query object of the `Avatars` area.
pub type AvatarsQuery = Placeholder;
/// Mutation object of the `Avatars` area.
pub type AvatarsMutation = user_application::graphql::RemoveAvatarMutation;
/// Query object of the `Oauth` area.
pub type OauthQuery = Placeholder;
/// Mutation object of the `Oauth` area.
pub type OauthMutation = Placeholder;

/// The query objects of every area.
#[derive(MergedObject, Default)]
pub struct QuerySlots(
    AuthQuery,
    UsersQuery,
    TwoFactorQuery,
    ProfileQuery,
    ResetQuery,
    PasskeysQuery,
    SocialQuery,
    AvatarsQuery,
    OauthQuery,
);

/// The mutation objects of every area.
#[derive(MergedObject, Default)]
pub struct MutationSlots(
    AuthMutation,
    UsersMutation,
    TwoFactorMutation,
    ProfileMutation,
    ResetMutation,
    PasskeysMutation,
    PasskeyRegistrationMutation,
    SocialMutation,
    AvatarsMutation,
    OauthMutation,
);

impl std::fmt::Debug for QuerySlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuerySlots").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for MutationSlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MutationSlots").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
