//! `service routes-export`: the route file of the API gateway, derived from the `OpenAPI` document
//! of the service (story 15.8).
//!
//! The document is built from the same route definitions that serve traffic, so the file lists
//! exactly the operations the router answers, and the `GraphQL` endpoint, which the document does
//! not describe. `/metrics` and `/healthz` are never in the document
//! and are dropped even if a route adds them. `make routes-drift` regenerates the file and fails
//! when `deploy/routes/user-service.json` differs.

use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use utoipa::openapi::path::Operation;
use utoipa::openapi::{OpenApi, PathItem, RefOr};

/// The catalogue service name of the routes.
const SERVICE: &str = "user-service";

/// Placeholder of the upstream id: replaced with the id of the upstream (`GET /api/upstreams`)
/// before the file is sent to the gateway.
const UPSTREAM: &str = "UPSTREAM";

/// Paths that are never routed through the gateway: the management listener serves them.
const UNROUTED: [&str; 2] = ["/metrics", "/healthz"];

/// Operations that a client calls without a token although the document inherits the global
/// security requirement: the sign-in, token, OAuth token, registration and password reset endpoints and the
/// health probe. Operations that the document marks with an empty `security` list are anonymous too.
const ANONYMOUS: [(&str, &str); 9] = [
    ("GET", "/api/health"),
    ("PATCH", "/api/users/confirm"),
    ("POST", "/api/oauth/token"),
    ("POST", "/api/reset-password"),
    ("POST", "/api/reset-password/confirm"),
    ("POST", "/api/signin"),
    ("POST", "/api/signin/2fa"),
    ("POST", "/api/token"),
    ("POST", "/api/users"),
];

/// Operations of a signed-in user that the gateway lets through without a token or a role of its own.
/// The service refuses each of them without a token, with a session that has ended and, for the
/// picture, for another user (`crates/service/tests/integration/gateway_open_routes.rs`).
const CHECKED_BY_THE_SERVICE: [(&str, &str); 3] = [
    ("POST", "/api/signout"),
    ("DELETE", "/api/users/{id}/avatar"),
    ("POST", "/api/users/{id}/avatar"),
];

/// Paths that a browser reaches by navigation or as an image, so the gateway adds no CORS policy.
const NAVIGATION: [&str; 4] = [
    "/api/auth/social/",
    "/api/avatars/",
    "/api/health",
    "/api/oauth/authorize",
];

/// The `GraphQL` endpoint: it is no operation of the `OpenAPI` document, but the router serves it and
/// the gateway must route it. Only `POST` is routed (the explorer of `GET` exists in `dev` only). The
/// sign-in and registration mutations need no token, and the resolvers enforce the rest, so the
/// gateway lets every request through.
const GRAPHQL_PATH: &str = "/api/graphql";

/// Largest body of a request without payload, such as a read or a sign-in redirect.
const SMALL_BODY_BYTES: u64 = 1024;

/// Largest JSON body, equal to the default of `HTTP_MAX_BODY_BYTES`.
const JSON_BODY_BYTES: u64 = 65_536;

/// Largest multipart body: the default of `AVATAR_MAX_BYTES` (2 MiB) and 64 KiB of framing.
const MULTIPART_BODY_BYTES: u64 = 2_097_152 + 65_536;

const REQUEST_TIMEOUT_MS: u64 = 30_000;
const IDLE_TIMEOUT_MS: u64 = 60_000;
const CORS_MAX_AGE_SECONDS: u64 = 3_600;

/// The CRM origin of the reference configuration; the real origin is set when the file is sent.
const CORS_ORIGIN: &str = "https://crm.example.test";

/// What the gateway decides per route besides the methods.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Attributes {
    path: String,
    anonymous: bool,
    body_limit: u64,
    cors: bool,
}

/// The route file of the real router, as JSON, formatted as Prettier does, that ends with a newline.
#[must_use]
pub fn json() -> String {
    render(&crate::openapi::document())
}

/// The route file of a document.
#[must_use]
pub fn render(document: &OpenApi) -> String {
    let mut text = String::new();
    let start = Place {
        depth: 0,
        column: 0,
        comma: false,
    };
    write_value(&mut text, &routes(document), start);
    text.push('\n');
    text
}

/// The width at which Prettier breaks a line (`printWidth` of `.prettierrc.yml`), which the file
/// has to respect for `make lint-prettier`.
const PRINT_WIDTH: usize = 100;

/// Where a value is written: its depth, the column where it starts and whether a comma follows.
#[derive(Clone, Copy)]
struct Place {
    depth: usize,
    column: usize,
    comma: bool,
}

/// Writes `value` as Prettier prints JSON: objects with one member per line and the arrays of
/// scalars on one line when that fits.
fn write_value(out: &mut String, value: &Value, place: Place) {
    match value {
        Value::Object(members) if !members.is_empty() => write_object(out, members, place.depth),
        Value::Array(items) if !items.is_empty() => write_array(out, items, place),
        Value::Object(_)
        | Value::Array(_)
        | Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_) => out.push_str(&value.to_string()),
    }
}

fn write_object(out: &mut String, members: &Map<String, Value>, depth: usize) {
    let inner = depth.saturating_add(1);
    let indent = "  ".repeat(inner);
    out.push_str("{\n");
    let count = members.len();
    for (position, (key, member)) in members.iter().enumerate() {
        let head = format!("{indent}{}: ", Value::String(key.clone()));
        out.push_str(&head);
        let last = position.saturating_add(1) == count;
        let place = Place {
            depth: inner,
            column: head.len(),
            comma: !last,
        };
        write_value(out, member, place);
        out.push_str(if last { "\n" } else { ",\n" });
    }
    out.push_str(&"  ".repeat(depth));
    out.push('}');
}

fn write_array(out: &mut String, items: &[Value], place: Place) {
    let scalars = items
        .iter()
        .all(|item| !item.is_object() && !item.is_array());
    let inline = format!(
        "[{}]",
        items
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    let width = place
        .column
        .saturating_add(inline.len())
        .saturating_add(usize::from(place.comma));
    if scalars && width <= PRINT_WIDTH {
        out.push_str(&inline);
        return;
    }
    let inner = place.depth.saturating_add(1);
    let indent = "  ".repeat(inner);
    out.push_str("[\n");
    let count = items.len();
    for (position, item) in items.iter().enumerate() {
        out.push_str(&indent);
        let last = position.saturating_add(1) == count;
        let item_place = Place {
            depth: inner,
            column: indent.len(),
            comma: !last,
        };
        write_value(out, item, item_place);
        out.push_str(if last { "\n" } else { ",\n" });
    }
    out.push_str(&"  ".repeat(place.depth));
    out.push(']');
}

fn routes(document: &OpenApi) -> Value {
    let mut grouped: BTreeMap<Attributes, BTreeSet<&'static str>> = BTreeMap::new();
    for (path, item) in &document.paths.paths {
        if UNROUTED.contains(&path.as_str()) {
            continue;
        }
        for (method, operation) in operations(item) {
            grouped
                .entry(attributes(path, method, operation))
                .or_default()
                .insert(method);
        }
    }
    grouped
        .entry(Attributes {
            path: GRAPHQL_PATH.to_owned(),
            anonymous: true,
            body_limit: JSON_BODY_BYTES,
            cors: true,
        })
        .or_default()
        .insert("POST");
    let routes: Vec<Value> = grouped
        .iter()
        .map(|(attributes, methods)| route(attributes, methods))
        .collect();
    json!({ "routes": routes })
}

fn operations(item: &PathItem) -> impl Iterator<Item = (&'static str, &Operation)> {
    [
        ("DELETE", &item.delete),
        ("GET", &item.get),
        ("HEAD", &item.head),
        ("PATCH", &item.patch),
        ("POST", &item.post),
        ("PUT", &item.put),
    ]
    .into_iter()
    .filter_map(|(method, operation)| operation.as_ref().map(|operation| (method, operation)))
}

fn attributes(path: &str, method: &str, operation: &Operation) -> Attributes {
    Attributes {
        path: path.to_owned(),
        anonymous: anonymous(path, method, operation),
        body_limit: body_limit(operation),
        cors: !NAVIGATION.iter().any(|prefix| path.starts_with(prefix)),
    }
}

fn anonymous(path: &str, method: &str, operation: &Operation) -> bool {
    let named = (method, path);
    operation.security.as_ref().is_some_and(Vec::is_empty)
        || ANONYMOUS.contains(&named)
        || CHECKED_BY_THE_SERVICE.contains(&named)
}

fn body_limit(operation: &Operation) -> u64 {
    match &operation.request_body {
        None => SMALL_BODY_BYTES,
        Some(RefOr::T(body)) if body.content.contains_key("multipart/form-data") => {
            MULTIPART_BODY_BYTES
        }
        Some(_) => JSON_BODY_BYTES,
    }
}

fn route(attributes: &Attributes, methods: &BTreeSet<&'static str>) -> Value {
    let cors = attributes.cors.then(|| {
        json!({
            "origins": [CORS_ORIGIN],
            "methods": methods,
            "headers": ["Accept", "Authorization", "Content-Type", "X-Correlation-Id", "X-Request-Id"],
            "allowCredentials": true,
            "maxAgeSeconds": CORS_MAX_AGE_SECONDS,
        })
    });
    let mut route: Map<String, Value> = [
        ("methods", json!(methods)),
        ("pathPattern", json!(attributes.path)),
        ("service", json!(SERVICE)),
        ("upstreamId", json!(UPSTREAM)),
        ("anonymous", json!(attributes.anonymous)),
        ("enforcement", json!("enforce")),
        ("bodyLimitBytes", json!(attributes.body_limit)),
        ("requestTimeoutMs", json!(REQUEST_TIMEOUT_MS)),
        ("idleTimeoutMs", json!(IDLE_TIMEOUT_MS)),
        ("retryPolicy", json!("none")),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect();
    if let Some(cors) = cors {
        route.insert("cors".to_owned(), cors);
    }
    Value::Object(route)
}

#[cfg(test)]
mod tests;
