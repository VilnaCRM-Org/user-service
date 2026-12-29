//! The input object `createUserInput`.

/// The arguments of `createUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct CreateUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The address of the new account.
    pub email: String,
    /// The initials of the new account.
    pub initials: String,
    /// The password of the new account.
    pub password: String,
    /// The version of the privacy text that the visitor accepted.
    pub accepted_privacy_version: Option<String>,
}

impl std::fmt::Debug for CreateUserInput {
    /// Prints the address and leaves the password out of every log line.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CreateUserInput")
            .field("email", &self.email)
            .finish_non_exhaustive()
    }
}

crate::graphql::input::input_object!(CreateUserInput, "createUserInput", "Creates a User.", { client_mutation_id: Option<String> => "clientMutationId", email: String => "email", initials: String => "initials", password: String => "password", accepted_privacy_version: Option<String> => "acceptedPrivacyVersion" });

#[cfg(test)]
mod tests;
