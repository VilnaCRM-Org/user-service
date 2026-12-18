//! The input object `deleteUserInput`.

use async_graphql::ID;

/// The arguments of `deleteUser`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteUserInput {
    /// The IRI of the user to delete.
    pub id: ID,
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
}

crate::graphql::input::input_object!(DeleteUserInput, "deleteUserInput", "Deletes a User.", { id: ID => "id", client_mutation_id: Option<String> => "clientMutationId" });

#[cfg(test)]
mod tests;
