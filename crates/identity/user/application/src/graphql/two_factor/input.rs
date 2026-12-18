//! The input objects of the four two-factor mutations.

/// One input object: the struct with the fields given, its redacted `Debug` form and the schema
/// entry and parser of the shared `input_object!` macro.
macro_rules! input {
    ($input:ident, $name:literal, $description:literal, { $($field:ident : $ty:ty => $gql:literal, $doc:literal);+ $(;)? }) => {
        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[derive(Clone, PartialEq, Eq)]
        pub struct $input {
            $(
                #[doc = $doc]
                pub $field: $ty,
            )+
        }

        impl std::fmt::Debug for $input {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($input))
                    .field("client_mutation_id", &self.client_mutation_id)
                    .finish_non_exhaustive()
            }
        }

        crate::graphql::input::input_object!($input, $name, $description, { $($field: $ty => $gql),+ });
    };
}

input!(
    SetupTwoFactorUserInput,
    "setupTwoFactorUserInput",
    "SetupTwoFactors a AuthPayload.",
    { client_mutation_id: Option<String> => "clientMutationId", "Echoed in the payload." }
);
input!(
    ConfirmTwoFactorUserInput,
    "confirmTwoFactorUserInput",
    "ConfirmTwoFactors a AuthPayload.",
    { client_mutation_id: Option<String> => "clientMutationId", "Echoed in the payload."; two_factor_code: String => "twoFactorCode", "The code of the authenticator application or a recovery code." }
);
input!(
    DisableTwoFactorUserInput,
    "disableTwoFactorUserInput",
    "DisableTwoFactors a AuthPayload.",
    { client_mutation_id: Option<String> => "clientMutationId", "Echoed in the payload."; two_factor_code: String => "twoFactorCode", "The code of the authenticator application or a recovery code." }
);
input!(
    RegenerateRecoveryCodesUserInput,
    "regenerateRecoveryCodesUserInput",
    "RegenerateRecoveryCodess a AuthPayload.",
    { client_mutation_id: Option<String> => "clientMutationId", "Echoed in the payload." }
);

#[cfg(test)]
mod tests;
