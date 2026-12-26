//! The running release: `GET /version.json` names the commit of the image, so that the platform sees
//! from outside when a rollout has ended.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

/// Answers the commit, or `null` for a build that names none.
///
/// The answer is `no-store`, as every answer of the service that sets no other policy.
pub async fn version(State(commit): State<Arc<str>>) -> Json<Value> {
    let commit = Some(&*commit).filter(|sha| !sha.is_empty());
    Json(json!({ "commit": commit }))
}

#[cfg(test)]
mod tests;
