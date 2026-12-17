//! The payload of `deleteUser`: `deleteUserPayload` and the `deleteUserPayloadData` it holds.

use async_graphql::{ID, Object};

/// The part of the payload that names the removed user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteUserPayloadData {
    /// The IRI of the removed user.
    pub id: ID,
}

/// Deletes a User.
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "deleteUserPayloadData")]
impl DeleteUserPayloadData {
    pub async fn id(&self) -> ID {
        self.id.clone()
    }
}

/// The payload of the mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteUserPayload {
    /// The removed user.
    pub user: Option<DeleteUserPayloadData>,
    /// The `clientMutationId` of the input.
    pub client_mutation_id: Option<String>,
}

/// Deletes a User.
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "deleteUserPayload")]
impl DeleteUserPayload {
    pub async fn user(&self) -> Option<DeleteUserPayloadData> {
        self.user.clone()
    }

    pub async fn client_mutation_id(&self) -> Option<String> {
        self.client_mutation_id.clone()
    }
}

/// The payload of the deletion of the user `iri`, echoing `client_mutation_id`.
#[must_use]
pub fn removed(iri: &str, client_mutation_id: Option<String>) -> DeleteUserPayload {
    DeleteUserPayload {
        user: Some(DeleteUserPayloadData { id: ID::from(iri) }),
        client_mutation_id,
    }
}

#[cfg(test)]
mod tests;
