//! Object storage port and the way its failure reaches a client.
//!
//! The port lives in the shared domain crate so that the in-memory fake of `test-support` can
//! implement it; this module re-exports it and maps a storage failure to a 503 problem.

use axum::http::StatusCode;
use shared_domain::error_chain;
pub use shared_domain::port::storage::{ObjectStore, StorageError, StoredObject};

use crate::http::problem::Problem;

impl From<StorageError> for Problem {
    /// A store that fails is a 503 without detail: the text of the store never reaches the client;
    /// the error chain is logged once at `ERROR`.
    fn from(error: StorageError) -> Self {
        tracing::error!(error = %error_chain(&error), "object store failed");
        Self::new(StatusCode::SERVICE_UNAVAILABLE)
    }
}

#[cfg(test)]
mod tests;
