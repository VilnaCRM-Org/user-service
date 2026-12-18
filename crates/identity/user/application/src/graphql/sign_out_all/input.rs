//! The input object `signOutAllUserInput`.

/// The arguments of `signOutAllUser`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutAllUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
}

crate::graphql::input::input_object!(SignOutAllUserInput, "signOutAllUserInput", "SignOutAlls a AuthPayload.", { client_mutation_id: Option<String> => "clientMutationId" });

#[cfg(test)]
mod tests;
