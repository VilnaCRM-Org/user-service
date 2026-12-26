//! The input object `refreshTokenUserInput`.

use crate::command::refresh_token::RefreshTokenRequest;
use crate::http::refresh_token::body::RefreshTokenBody;

/// The arguments of `refreshTokenUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct RefreshTokenUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The refresh token the client holds.
    pub refresh_token: String,
}

impl std::fmt::Debug for RefreshTokenUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshTokenUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

impl RefreshTokenUserInput {
    /// The body that the rules of the refresh check, and the request that it makes from
    /// `client_address`.
    #[must_use]
    pub fn into_parts(self, client_address: String) -> (RefreshTokenBody, RefreshTokenRequest) {
        let request = RefreshTokenRequest {
            refresh_token: self.refresh_token.clone(),
            client_address,
        };
        (
            RefreshTokenBody {
                refresh_token: self.refresh_token,
            },
            request,
        )
    }
}

crate::graphql::input::input_object!(RefreshTokenUserInput, "refreshTokenUserInput", "RefreshTokens a AuthPayload.", { client_mutation_id: Option<String> => "clientMutationId", refresh_token: String => "refreshToken" });

#[cfg(test)]
mod tests;
