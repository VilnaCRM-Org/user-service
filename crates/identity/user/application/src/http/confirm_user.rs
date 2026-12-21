//! `PATCH /api/users/confirm`.

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use serde::Deserialize;
use shared_application::http::ValidationProblem;
use shared_application::http::problem::Violation;
use shared_application::http::{ApiJson, Problem};
use shared_domain::{BusError, CommandBus, QueryBus};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::confirm_user::{ConfirmUser, ConfirmUserError, ConfirmationTarget};
use crate::http::create_user::input::CODE_BLANK;
use crate::query::get_user::UserView;

/// The body of a confirmation.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = User::ConfirmUserDto::jsonMergePatch)]
pub struct ConfirmUserDto {
    /// The token of the confirmation mail.
    #[serde(default)]
    #[schema(required = true, min_length = 1, pattern = r"^[^\u0000]+$")]
    pub token: String,
}

/// The 422 problem of a token that is blank, the PHP `NotBlank` rule of the token.
///
/// # Errors
///
/// The 422 problem with the violation.
pub fn check(token: &str) -> Result<(), Problem> {
    if token.is_empty() {
        Err(Problem::validation_failed(vec![Violation {
            property_path: "token".to_owned(),
            message: "not.blank".to_owned(),
            code: Some(CODE_BLANK.to_owned()),
        }]))
    } else {
        Ok(())
    }
}

/// The problem of a failed confirmation: 404 for a token that confirms nobody and for an account
/// that is gone, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_confirm(error: BusError<ConfirmUserError>) -> Problem {
    match error {
        BusError::Handler(ConfirmUserError::TokenNotFound) => Problem::translated(
            StatusCode::NOT_FOUND,
            ConfirmUserError::TOKEN_NOT_FOUND_TEMPLATE,
            Vec::new(),
        )
        .with_code(ConfirmUserError::TOKEN_NOT_FOUND_CODE),
        BusError::Handler(ConfirmUserError::UserNotFound) => Problem::translated(
            StatusCode::NOT_FOUND,
            ConfirmUserError::USER_NOT_FOUND_TEMPLATE,
            Vec::new(),
        )
        .with_code(ConfirmUserError::USER_NOT_FOUND_CODE),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(ConfirmUserError::Event(_) | ConfirmUserError::Store(_))) => {
            Problem::internal(&failure)
        }
    }
}

/// Confirms the account of `token` over the buses and returns it as it is after the confirmation.
///
/// # Errors
///
/// The 422 problem of a blank token, the 404 problem of a token that confirms nobody, the 500
/// problem when the store fails.
pub async fn confirm(
    queries: &Arc<dyn QueryBus>,
    commands: &Arc<dyn CommandBus>,
    token: &str,
) -> Result<UserView, Problem> {
    check(token)?;
    let found = queries
        .ask(ConfirmationTarget {
            token: token.to_owned(),
        })
        .await
        .map_err(of_confirm)?;
    commands
        .dispatch(ConfirmUser {
            token_hash: found.token_hash,
            user: found.user,
        })
        .await
        .map_err(of_confirm)?;
    Ok(UserView {
        confirmed: true,
        ..found.view
    })
}

/// Confirms a User.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON, 422 for a
/// blank token, 404 for a token that confirms nobody.
#[utoipa::path(
    patch,
    path = "/users/confirm",
    operation_id = "confirm_http",
    tag = "User",
    summary = "Confirms the User",
    description = "Confirms the User",
    request_body(content = ConfirmUserDto, content_type = "application/merge-patch+json"),
    responses(
        (status = 200, description = "User confirmed", content_type = "application/json"),
        (status = 400, description = "Bad request", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "Token not found or expired", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error", body = ValidationProblem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn confirm_http(
    State(queries): State<Arc<dyn QueryBus>>,
    State(commands): State<Arc<dyn CommandBus>>,
    ApiJson(body): ApiJson<ConfirmUserDto>,
) -> Result<StatusCode, Problem> {
    confirm(&queries, &commands, &body.token).await?;
    Ok(StatusCode::OK)
}

/// The route of the confirmation; `S` is the application state that holds the buses.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(confirm_http))
}

#[cfg(test)]
mod tests;
