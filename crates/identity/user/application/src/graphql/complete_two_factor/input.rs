//! The input object `completeTwoFactorUserInput`.

use crate::http::complete_two_factor::body::CompleteTwoFactorBody;

/// The arguments of `completeTwoFactorUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct CompleteTwoFactorUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The identifier that the sign-in answered with.
    pub pending_session_id: String,
    /// Six digits from the authenticator, or a recovery code.
    pub two_factor_code: String,
}

impl std::fmt::Debug for CompleteTwoFactorUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompleteTwoFactorUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

impl CompleteTwoFactorUserInput {
    /// The body that the rules of the completion check.
    #[must_use]
    pub fn into_body(self) -> CompleteTwoFactorBody {
        CompleteTwoFactorBody {
            pending_session_id: self.pending_session_id,
            two_factor_code: self.two_factor_code,
        }
    }
}

crate::graphql::input::input_object!(CompleteTwoFactorUserInput, "completeTwoFactorUserInput", "CompleteTwoFactors a AuthPayload.", { client_mutation_id: Option<String> => "clientMutationId", pending_session_id: String => "pendingSessionId", two_factor_code: String => "twoFactorCode" });

#[cfg(test)]
mod tests;
