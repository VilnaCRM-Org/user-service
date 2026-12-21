//! The input object `signOutUserInput`.

/// The arguments of `signOutUser`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
}

crate::graphql::input::input_object!(SignOutUserInput, "signOutUserInput", "SignOuts a AuthPayload.", { client_mutation_id: Option<String> => "clientMutationId" });

#[cfg(test)]
mod tests;
