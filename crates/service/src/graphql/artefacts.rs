//! The scaffolding API Platform puts in every `GraphQL` schema.
//!
//! It is the `Node` interface, the `Iterable` scalar, and the `EmptyResponse`, `HealthCheck` and
//! `AuthPayload` resources with their cursor connections and mutations (see
//! `.github/graphql-spec/spec`).
//!
//! None of them has state: a lookup answers `null`, a collection is empty, a mutation echoes
//! `clientMutationId`. A feature story whose type implements `Node` adds one variant to [`Node`].

use std::future::ready;

use async_graphql::{ID, Interface, Object, SimpleObject};
pub use shared_application::graphql::Iterable;
use shared_application::graphql::{CursorConnection, PageArgs, Resource, cursor, problem_to_error};
use user_application::graphql::cancel_email_change::CancelEmailChangeUserPayloadData;
use user_application::graphql::complete_two_factor::CompleteTwoFactorUserPayloadData;
use user_application::graphql::confirm_email_change::ConfirmEmailChangeUserPayloadData;
use user_application::graphql::delete_user::DeleteUserPayloadData;
use user_application::graphql::get_user::User;
use user_application::graphql::passkey_registration::{
    PasskeyRegistrationCompleteUserPayloadData, PasskeyRegistrationOptionsUserPayloadData,
};
use user_application::graphql::passkey_sign_in::{
    PasskeySignInCompleteUserPayloadData, PasskeySignInOptionsUserPayloadData,
};
use user_application::graphql::passkey_sign_up::{
    PasskeySignUpCompleteUserPayloadData, PasskeySignUpOptionsUserPayloadData,
};
use user_application::graphql::refresh_token::RefreshTokenUserPayloadData;
use user_application::graphql::sign_in::SignInUserPayloadData;
use user_application::graphql::sign_out::SignOutUserPayloadData;
use user_application::graphql::sign_out_all::SignOutAllUserPayloadData;
use user_application::graphql::social_identities::SocialIdentity;
use user_application::graphql::social_unlink::UnlinkSocialIdentityUserPayloadData;
use user_application::graphql::two_factor::{
    ConfirmTwoFactorUserPayloadData, DisableTwoFactorUserPayloadData,
    RegenerateRecoveryCodesUserPayloadData, SetupTwoFactorUserPayloadData,
};

/// A node, according to the Relay specification.
#[derive(Debug, Clone, Interface)]
#[graphql(field(name = "id", ty = "ID", desc = "The id of this node."))]
pub enum Node {
    /// An [`EmptyResponse`].
    EmptyResponse(EmptyResponse),
    /// A [`HealthCheck`].
    HealthCheck(HealthCheck),
    /// An [`AuthPayload`].
    AuthPayload(AuthPayload),
    /// A [`User`].
    User(User),
    /// The payload of `signInUser`.
    SignInUserPayloadData(Box<SignInUserPayloadData>),
    /// The payload of `completeTwoFactorUser`.
    CompleteTwoFactorUserPayloadData(Box<CompleteTwoFactorUserPayloadData>),
    /// The payload of `passkeySignUpOptionsUser`.
    PasskeySignUpOptionsUserPayloadData(Box<PasskeySignUpOptionsUserPayloadData>),
    /// The payload of `passkeySignUpCompleteUser`.
    PasskeySignUpCompleteUserPayloadData(Box<PasskeySignUpCompleteUserPayloadData>),
    /// The payload of `passkeyRegistrationOptionsUser`.
    PasskeyRegistrationOptionsUserPayloadData(Box<PasskeyRegistrationOptionsUserPayloadData>),
    /// The payload of `passkeyRegistrationCompleteUser`.
    PasskeyRegistrationCompleteUserPayloadData(Box<PasskeyRegistrationCompleteUserPayloadData>),
    /// The payload of `passkeySignInOptionsUser`.
    PasskeySignInOptionsUserPayloadData(Box<PasskeySignInOptionsUserPayloadData>),
    /// The payload of `passkeySignInCompleteUser`.
    PasskeySignInCompleteUserPayloadData(Box<PasskeySignInCompleteUserPayloadData>),
    /// The payload of `deleteUser`.
    DeleteUserPayloadData(DeleteUserPayloadData),
    /// The payload of `confirmEmailChangeUser`.
    ConfirmEmailChangeUserPayloadData(ConfirmEmailChangeUserPayloadData),
    /// The payload of `cancelEmailChangeUser`.
    CancelEmailChangeUserPayloadData(CancelEmailChangeUserPayloadData),
    /// The payload of `refreshTokenUser`.
    RefreshTokenUserPayloadData(Box<RefreshTokenUserPayloadData>),
    /// The payload of `setupTwoFactorUser`.
    SetupTwoFactorUserPayloadData(SetupTwoFactorUserPayloadData),
    /// The payload of `confirmTwoFactorUser`.
    ConfirmTwoFactorUserPayloadData(ConfirmTwoFactorUserPayloadData),
    /// The payload of `disableTwoFactorUser`.
    DisableTwoFactorUserPayloadData(DisableTwoFactorUserPayloadData),
    /// The payload of `regenerateRecoveryCodesUser`.
    RegenerateRecoveryCodesUserPayloadData(RegenerateRecoveryCodesUserPayloadData),
    /// The payload of `signOutUser`.
    SignOutUserPayloadData(Box<SignOutUserPayloadData>),
    /// The payload of `signOutAllUser`.
    SignOutAllUserPayloadData(Box<SignOutAllUserPayloadData>),
    /// A [`SocialIdentity`].
    SocialIdentity(SocialIdentity),
    /// The payload of `unlinkSocialIdentityUser`.
    UnlinkSocialIdentityUserPayloadData(UnlinkSocialIdentityUserPayloadData),
}

/// The query field `node`: nothing is a node of its own, so the answer is `null`.
#[derive(Debug, Default)]
pub struct NodeQuery;

#[Object]
impl NodeQuery {
    /// Fetches an object given its ID.
    async fn node(&self, #[graphql(desc = "ID of the object.")] id: ID) -> Option<Node> {
        drop(id);
        None
    }
}

/// Paging arguments are checked even though every collection is empty.
fn empty<T: Resource>(
    first: Option<i32>,
    last: Option<i32>,
    before: Option<String>,
    after: Option<String>,
) -> async_graphql::Result<Option<CursorConnection<T>>> {
    let args = PageArgs {
        first,
        last,
        before,
        after,
    };
    cursor::window(&args, 0).map_err(problem_to_error)?;
    Ok(Some(CursorConnection::empty()))
}

/// One scaffolding resource: its type, the query fields and the mutations with their inputs and
/// payloads. `$mutations` is empty for a resource that has no mutation.
macro_rules! scaffold {
    (
        $type:ident, $name:literal, $query:ident, $one:ident, $many:ident
        $(, mutations: $mutation:ident {
            $create:ident: $create_name:literal $create_input:ident $create_payload:ident
                ($create_input_name:literal, $create_payload_name:literal),
            $update:ident: $update_name:literal $update_input:ident $update_payload:ident
                ($update_input_name:literal, $update_payload_name:literal),
            $delete:ident: $delete_name:literal $delete_input:ident $delete_payload:ident
                ($delete_input_name:literal, $delete_payload_name:literal),
            $field:ident
        })?
    ) => {
        #[doc = concat!("The `", $name, "` resource.")]
        #[derive(Debug, Clone)]
        pub struct $type {
            /// The IRI of the resource.
            pub id: ID,
        }

        #[Object]
        impl $type {
            /// The IRI of the resource.
            async fn id(&self) -> ID {
                self.id.clone()
            }
        }

        impl Resource for $type {
            const NAME: &'static str = $name;
        }

        #[doc = concat!("Query fields of `", $name, "`: a lookup is `null`, a collection is empty.")]
        #[derive(Debug, Default)]
        pub struct $query;

        #[Object]
        #[expect(clippy::too_many_arguments, reason = "the four arguments of a cursor connection plus the context of the expansion")]
        impl $query {
            async fn $one(&self, _id: ID) -> Option<$type> {
                None
            }
            async fn $many(
                &self,
                #[graphql(desc = "Returns the first n elements from the list.")]
                first: Option<i32>,
                #[graphql(desc = "Returns the last n elements from the list.")]
                last: Option<i32>,
                #[graphql(desc = "Returns the elements in the list that come before the specified cursor.")]
                before: Option<String>,
                #[graphql(desc = "Returns the elements in the list that come after the specified cursor.")]
                after: Option<String>,
            ) -> async_graphql::Result<Option<CursorConnection<$type>>> {
                ready(empty(first, last, before, after)).await
            }
        }

        $(
            #[doc = concat!("Input of `", $create_name, "`.")]
            #[derive(Debug)]
            pub struct $create_input {
                /// Echoed in the payload.
                pub client_mutation_id: Option<String>,
            }

            input::input_type!(
                $create_input,
                $create_input_name,
                concat!("Input of `", $create_name, "`."),
                with_id: false,
                |_id, echoed| Self { client_mutation_id: echoed },
                |this| input::write(None, this.client_mutation_id.as_ref())
            );

            #[doc = concat!("Payload of `", $create_name, "`.")]
            #[derive(Debug, SimpleObject)]
            #[graphql(name = $create_payload_name)]
            pub struct $create_payload {
                /// The resource, always `null`.
                pub $field: Option<$type>,
                /// The `clientMutationId` of the input.
                pub client_mutation_id: Option<String>,
            }

            #[doc = concat!("Input of `", $update_name, "`.")]
            #[derive(Debug)]
            pub struct $update_input {
                /// The IRI of the resource.
                pub id: ID,
                /// Echoed in the payload.
                pub client_mutation_id: Option<String>,
            }

            input::input_type!(
                $update_input,
                $update_input_name,
                concat!("Input of `", $update_name, "`."),
                with_id: true,
                |id, echoed| Self { id, client_mutation_id: echoed },
                |this| input::write(Some(&this.id), this.client_mutation_id.as_ref())
            );

            #[doc = concat!("Payload of `", $update_name, "`.")]
            #[derive(Debug, SimpleObject)]
            #[graphql(name = $update_payload_name)]
            pub struct $update_payload {
                /// The resource, always `null`.
                pub $field: Option<$type>,
                /// The `clientMutationId` of the input.
                pub client_mutation_id: Option<String>,
            }

            #[doc = concat!("Input of `", $delete_name, "`.")]
            #[derive(Debug)]
            pub struct $delete_input {
                /// The IRI of the resource.
                pub id: ID,
                /// Echoed in the payload.
                pub client_mutation_id: Option<String>,
            }

            input::input_type!(
                $delete_input,
                $delete_input_name,
                concat!("Input of `", $delete_name, "`."),
                with_id: true,
                |id, echoed| Self { id, client_mutation_id: echoed },
                |this| input::write(Some(&this.id), this.client_mutation_id.as_ref())
            );

            #[doc = concat!("Payload of `", $delete_name, "`.")]
            #[derive(Debug, SimpleObject)]
            #[graphql(name = $delete_payload_name)]
            pub struct $delete_payload {
                /// The resource, always `null`.
                pub $field: Option<$type>,
                /// The `clientMutationId` of the input.
                pub client_mutation_id: Option<String>,
            }

            #[doc = concat!("Mutations of `", $name, "`: each echoes `clientMutationId`.")]
            #[derive(Debug, Default)]
            pub struct $mutation;

            #[Object]
            impl $mutation {
                #[doc = concat!("Creates a ", $name, ".")]
                #[graphql(name = $create_name)]
                async fn $create(&self, input: $create_input) -> Option<$create_payload> {
                    Some($create_payload { $field: None, client_mutation_id: input.client_mutation_id })
                }

                #[doc = concat!("Updates a ", $name, ".")]
                #[graphql(name = $update_name)]
                async fn $update(&self, input: $update_input) -> Option<$update_payload> {
                    Some($update_payload { $field: None, client_mutation_id: input.client_mutation_id })
                }

                #[doc = concat!("Deletes a ", $name, ".")]
                #[graphql(name = $delete_name)]
                async fn $delete(&self, input: $delete_input) -> Option<$delete_payload> {
                    Some($delete_payload { $field: None, client_mutation_id: input.client_mutation_id })
                }
            }
        )?
    };
}

scaffold!(
    EmptyResponse, "EmptyResponse", EmptyResponseQuery, empty_response, empty_responses,
    mutations: EmptyResponseMutation {
        create_empty_response: "createEmptyResponse" CreateEmptyResponseInput CreateEmptyResponsePayload
            ("createEmptyResponseInput", "createEmptyResponsePayload"),
        update_empty_response: "updateEmptyResponse" UpdateEmptyResponseInput UpdateEmptyResponsePayload
            ("updateEmptyResponseInput", "updateEmptyResponsePayload"),
        delete_empty_response: "deleteEmptyResponse" DeleteEmptyResponseInput DeleteEmptyResponsePayload
            ("deleteEmptyResponseInput", "deleteEmptyResponsePayload"),
        empty_response
    }
);

scaffold!(
    HealthCheck, "HealthCheck", HealthCheckQuery, health_check, health_checks,
    mutations: HealthCheckMutation {
        create_health_check: "createHealthCheck" CreateHealthCheckInput CreateHealthCheckPayload
            ("createHealthCheckInput", "createHealthCheckPayload"),
        update_health_check: "updateHealthCheck" UpdateHealthCheckInput UpdateHealthCheckPayload
            ("updateHealthCheckInput", "updateHealthCheckPayload"),
        delete_health_check: "deleteHealthCheck" DeleteHealthCheckInput DeleteHealthCheckPayload
            ("deleteHealthCheckInput", "deleteHealthCheckPayload"),
        health_check
    }
);

scaffold!(
    AuthPayload,
    "AuthPayload",
    AuthPayloadQuery,
    auth_payload,
    auth_payloads
);

mod input;

#[cfg(test)]
mod tests;
