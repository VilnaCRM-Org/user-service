//! The cap on the password checks of one client at once (`PASSWORD_HASH_MAX_PER_CLIENT`).
//!
//! It names the client of each request to the gate of the hashers, which refuses a hash over the
//! cap with the busy failure of a full queue.

use std::sync::{Arc, LazyLock};

use axum::extract::{Request, State};
use axum::http::header::RETRY_AFTER;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use shared_application::rate_limit::target::bucket_address;
use user_infrastructure::crypto::{ClientGate, ClientName, RequestWork, scoped};

use crate::http::client_address::OwnAddress;

/// The bucket of the address, built only when the request hashes.
fn client_name(address: &OwnAddress) -> ClientName {
    let address = address.0;
    LazyLock::new(Box::new(move || bucket_address(&address.to_string())))
}

/// Runs the request as work of its client. A request without an address of its own is not capped:
/// the queue of the hashers bounds it. A `503` of a refused hash says when to try again.
pub(crate) async fn limit_password_checks(
    State(gate): State<Arc<ClientGate>>,
    request: Request,
    next: Next,
) -> Response {
    let client = request.extensions().get::<OwnAddress>().map(client_name);
    let work = RequestWork::new(gate, client);
    let mut response = scoped(Arc::clone(&work), next.run(request)).await;
    if work.refused() && response.status() == StatusCode::SERVICE_UNAVAILABLE {
        response
            .headers_mut()
            .entry(RETRY_AFTER)
            .or_insert(HeaderValue::from_static("1"));
    }
    response
}
