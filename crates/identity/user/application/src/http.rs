//! The REST adapters of the user context: one module per operation, and the router that serves
//! them.

pub mod caller;
pub mod create_user;
pub mod get_user;
pub mod list_users;

use std::sync::Arc;

use axum::extract::FromRef;
use shared_domain::QueryBus;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

/// The routes of the user reads; `S` is the application state that holds the query bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(list_users::list_users))
        .routes(routes!(get_user::get_user))
}

#[cfg(test)]
mod tests;
