//! The input object `deleteUserInput`.

use async_graphql::ID;

/// The arguments of `deleteUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct DeleteUserInput {
    /// The IRI of the user to delete.
    pub id: ID,
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The second-factor code, required when the account has two-factor authentication on.
    pub two_factor_code: Option<String>,
}

crate::graphql::input::input_object!(DeleteUserInput, "deleteUserInput", "Deletes a User.", { id: ID => "id", client_mutation_id: Option<String> => "clientMutationId", two_factor_code: Option<String> => "twoFactorCode" });

impl std::fmt::Debug for DeleteUserInput {
    /// Prints the IRI and leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeleteUserInput")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
