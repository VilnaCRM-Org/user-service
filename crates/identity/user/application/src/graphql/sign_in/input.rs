//! The input object `signInUserInput`.

use crate::http::sign_in::body::SignInBody;

/// The arguments of `signInUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct SignInUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The e-mail address of the account.
    pub email: String,
    /// The password of the account.
    pub password: String,
    /// Whether to stay signed in for longer.
    pub remember_me: Option<bool>,
}

impl std::fmt::Debug for SignInUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

impl SignInUserInput {
    /// The body that the rules of the sign-in check.
    #[must_use]
    pub fn into_body(self) -> SignInBody {
        SignInBody {
            email: self.email,
            password: self.password,
            remember_me: self.remember_me.unwrap_or(false),
        }
    }
}

crate::graphql::input::input_object!(SignInUserInput, "signInUserInput", "SignIns a AuthPayload.", { client_mutation_id: Option<String> => "clientMutationId", email: String => "email", password: String => "password", remember_me: Option<bool> => "rememberMe" });

#[cfg(test)]
mod tests;
