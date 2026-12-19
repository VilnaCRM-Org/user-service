//! The input object `removeAvatarUserInput`.

use async_graphql::ID;

/// The arguments of `removeAvatarUser`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveAvatarUserInput {
    /// The IRI of the user whose avatar is removed.
    pub id: ID,
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
}

crate::graphql::input::input_object!(RemoveAvatarUserInput, "removeAvatarUserInput", "RemoveAvatars a User.", { id: ID => "id", client_mutation_id: Option<String> => "clientMutationId" });

#[cfg(test)]
mod tests;
