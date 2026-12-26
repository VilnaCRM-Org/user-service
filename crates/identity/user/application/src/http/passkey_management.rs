//! `GET /api/passkeys` and `DELETE /api/passkeys/{id}`: the passkeys of the signed-in user.
//!
//! The list answers the identifier, the name and the dates of each passkey, never the public key or
//! the counter. The removal answers 204 for a passkey of the caller and 404 for any other
//! identifier, another user's included, so that the answer says nothing about the passkeys of
//! others. Like the unlink of a provider it needs a recent sign-in and, when the account has
//! two-factor authentication on, the `twoFactorCode` of the optional JSON body, and it refuses to
//! remove the last way to sign in.

use std::sync::Arc;
use std::time::SystemTime;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use serde::Serialize;
use shared_application::http::{ApiPath, ClientDetails, Problem};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::passkey_management::{PasskeyManagementHandler, PasskeySummary, RemovePasskey};
use crate::http::caller::Caller;
use crate::http::step_up_body::{StepUpBody, two_factor_code};
use crate::problem::passkey_management::of_passkey_management;
use crate::problem::passkey_registration::PasskeyRegistrationRejection;

/// What the passkey management routes need.
#[derive(Debug, Clone)]
pub struct PasskeyManagementState {
    /// Lists and removes the passkeys of signed-in users.
    pub handler: Arc<PasskeyManagementHandler>,
}

/// One passkey of the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = PasskeyOutput)]
pub struct PasskeyOutput {
    /// The identifier of the passkey, which the removal takes.
    #[schema(example = "018dd6ba-e901-7a8c-b27d-65d122caca6d")]
    pub id: String,
    /// The name of the passkey.
    #[schema(example = "Phone")]
    pub label: String,
    /// When the passkey was registered.
    #[schema(format = "date-time", example = "2027-01-01T00:00:00Z")]
    pub created_at: String,
    /// When the passkey last signed in; absent for a passkey that never did.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(format = "date-time", example = "2027-01-02T00:00:00Z")]
    pub last_used_at: Option<String>,
}

/// `YYYY-MM-DDTHH:MM:SSZ`: RFC 3339 in UTC.
fn timestamp(time: SystemTime) -> String {
    OffsetDateTime::from(time)
        .format(&Rfc3339)
        .unwrap_or_default()
}

impl From<PasskeySummary> for PasskeyOutput {
    fn from(summary: PasskeySummary) -> Self {
        Self {
            id: summary.id,
            label: summary.label,
            created_at: timestamp(summary.created_at),
            last_used_at: summary.last_used_at.map(timestamp),
        }
    }
}

/// Lists the passkeys of the caller, the oldest first.
///
/// # Errors
///
/// 401 without a token, 403 for a token without the user role.
#[utoipa::path(
    get,
    path = "/passkeys",
    operation_id = "passkey_list_http",
    tag = "Authentication",
    summary = "List the passkeys of the authenticated user",
    description = "Returns the id, the label and the dates of the passkeys of the authenticated user, the oldest first. The public key and the counter are never returned.",
    responses(
        (status = 200, description = "The passkeys of the user", body = [PasskeyOutput], content_type = "application/json"),
        (status = 401, description = "Authentication required", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn passkey_list_http(
    State(state): State<PasskeyManagementState>,
    Caller(principal): Caller,
) -> Result<Json<Vec<PasskeyOutput>>, PasskeyRegistrationRejection> {
    let passkeys = state
        .handler
        .list(Some(&principal))
        .await
        .map_err(of_passkey_management)?;
    Ok(Json(
        passkeys.into_iter().map(PasskeyOutput::from).collect(),
    ))
}

/// Removes a passkey of the caller.
///
/// # Errors
///
/// 401 without a token and for a wrong second-factor code, 403 for a sign-in that is not recent and
/// for a missing second-factor code, 404 for a passkey that the caller does not have, 409 for the
/// last way to sign in.
#[utoipa::path(
    delete,
    path = "/passkeys/{id}",
    operation_id = "passkey_delete_http",
    tag = "Authentication",
    summary = "Remove a passkey of the authenticated user",
    description = "Removes a passkey of the authenticated user. Requires a recent sign-in (an older session answers 403, `Re-authentication required.`) and, when two-factor authentication is enabled, a valid `twoFactorCode` in the optional JSON body (a missing code answers 403, a wrong one 401, `Invalid two-factor code.`). A passkey that the user does not have, another user's included, answers 404. The last way to sign in of an account without a known password cannot be removed (409).",
    params(("id" = String, Path, description = "Passkey identifier, as the list answers it.", pattern = r"^[^\u0000]+$", example = "018dd6ba-e901-7a8c-b27d-65d122caca6d")),
    request_body(
        content = StepUpBody,
        content_type = "application/json",
        description = "Second factor, required when two-factor authentication is enabled.",
    ),
    responses(
        (status = 204, description = "Passkey removed"),
        (status = 401, description = "Authentication required or invalid two-factor code", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied, re-authentication required or two-factor code required", body = Problem, content_type = "application/problem+json"),
        (status = 423, description = "The second factor of the account is locked after too many wrong codes", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Passkey not found", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "The last way to sign in cannot be removed", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn passkey_delete_http(
    State(state): State<PasskeyManagementState>,
    Caller(principal): Caller,
    client: ClientDetails,
    ApiPath(id): ApiPath<String>,
    body: Bytes,
) -> Result<StatusCode, PasskeyRegistrationRejection> {
    state
        .handler
        .remove(
            Some(&principal),
            &RemovePasskey {
                id,
                two_factor_code: two_factor_code(&body),
                client_address: client.ip_address,
            },
        )
        .await
        .map_err(of_passkey_management)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The routes of the passkey management; `S` is the application state that holds the
/// [`PasskeyManagementState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    PasskeyManagementState: FromRef<S>,
{
    let router = OpenApiRouter::new()
        .routes(routes!(passkey_list_http))
        .routes(routes!(passkey_delete_http));
    super::optional_bodies(router, &["/passkeys/{id}"])
}

#[cfg(test)]
mod tests;
