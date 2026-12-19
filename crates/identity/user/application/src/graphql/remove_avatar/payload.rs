//! The payload of `removeAvatarUser`: `removeAvatarUserPayload`.

use async_graphql::Object;

use crate::graphql::get_user::user::User;

/// The payload of the mutation: the user without its avatar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveAvatarUserPayload {
    /// The user as it is after the removal.
    pub user: Option<User>,
    /// The `clientMutationId` of the input.
    pub client_mutation_id: Option<String>,
}

/// RemoveAvatars a User.
#[expect(
    clippy::doc_markdown,
    reason = "the doc comment is the schema description of the contract, in the wording of API Platform"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "removeAvatarUserPayload")]
impl RemoveAvatarUserPayload {
    pub async fn user(&self) -> Option<User> {
        self.user.clone()
    }

    pub async fn client_mutation_id(&self) -> Option<String> {
        self.client_mutation_id.clone()
    }
}

#[cfg(test)]
mod tests;
