//! Authentication and access control of every request (PHP `DualAuthenticator`,
//! `PublicAccessResolver` and the `access_control` list of `security.yaml`).
//!
//! The access token is the bearer of the `Authorization` header, or else the `__Host-auth_token`
//! cookie; the bearer wins when both are present. A request to a public path is never
//! authenticated. A token that is present and wrong is a 401 whatever the path requires; a request
//! without a token is a 401 only where the path requires a role.

use std::future::{Future, ready};
use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{AUTHORIZATION, COOKIE, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::Problem;
use user_domain::access_token::{AccessTokenVerifier, Principal, ROLE_SERVICE, ROLE_USER};

/// The cookie that carries the access token of a browser session.
pub const AUTH_COOKIE: &str = "__Host-auth_token";

/// The detail of the 401 document, whatever made the authentication fail.
const AUTHENTICATION_REQUIRED: &str = "Authentication required.";

/// The detail of the 403 document.
const ACCESS_DENIED: &str = "Access Denied.";

const BEARER_PREFIX: &str = "Bearer ";

/// What a path demands of the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    /// Nothing: anyone may call it.
    Public,
    /// The caller holds this role.
    Role(&'static str),
    /// The caller is authenticated, whatever the roles.
    Authenticated,
}

/// One entry of the access-control list: the first entry that matches decides.
struct Rule {
    matches: fn(&str) -> bool,
    methods: &'static [Method],
    access: Access,
}

impl Rule {
    fn applies(&self, method: &Method, path: &str) -> bool {
        (self.methods.is_empty() || self.methods.contains(method)) && (self.matches)(path)
    }
}

fn is_users(path: &str) -> bool {
    path == "/api/users"
}

fn is_confirm(path: &str) -> bool {
    path == "/api/users/confirm"
}

fn is_reset(path: &str) -> bool {
    path.starts_with("/api/reset-password")
}

fn is_social(path: &str) -> bool {
    path.starts_with("/api/auth/social")
}

fn is_sign_in(path: &str) -> bool {
    path.starts_with("/api/signin")
}

fn is_passkey_entry(path: &str) -> bool {
    path.strip_prefix("/api/passkeys/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(flow, step)| {
            matches!(flow, "signup" | "signin") && matches!(step, "options" | "complete")
        })
}

fn is_token(path: &str) -> bool {
    path == "/api/token"
}

fn is_oauth_token(path: &str) -> bool {
    path == "/api/oauth/token"
}

fn is_docs(path: &str) -> bool {
    path.starts_with("/api/docs")
}

fn is_avatar(path: &str) -> bool {
    path.starts_with("/api/avatars/")
}

fn is_health(path: &str) -> bool {
    path.starts_with("/api/health")
}

fn is_well_known(path: &str) -> bool {
    path.starts_with("/api/.well-known")
}

fn is_liveness(path: &str) -> bool {
    path.starts_with("/healthz") || path == "/ping"
}

fn is_version(path: &str) -> bool {
    path == "/version.json"
}

fn is_batch(path: &str) -> bool {
    path == "/api/users/batch"
}

fn is_graphql(path: &str) -> bool {
    path.starts_with("/api/graphql")
}

fn is_api(path: &str) -> bool {
    path.starts_with("/api/")
}

fn is_authorize(path: &str) -> bool {
    path.starts_with("/authorize")
}

/// Paths that are never authenticated, even when a token is presented (PHP
/// `PublicAccessResolver`). The liveness paths are added: a stale token must not fail a probe.
const UNAUTHENTICATED: &[Rule] = &[
    Rule {
        matches: is_users,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_confirm,
        methods: &[Method::PATCH],
        access: Access::Public,
    },
    Rule {
        matches: is_reset,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_sign_in,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_passkey_entry,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_token,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_oauth_token,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_docs,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_health,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_well_known,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_liveness,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_version,
        methods: &[],
        access: Access::Public,
    },
];

/// The access-control list of `security.yaml`, in its order. `/api/graphql` is open for every
/// method: PHP opens `POST`, and the explorer of the development environment is a `GET`.
const ACCESS_CONTROL: &[Rule] = &[
    Rule {
        matches: is_users,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_confirm,
        methods: &[Method::PATCH],
        access: Access::Public,
    },
    Rule {
        matches: is_reset,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_social,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_sign_in,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_passkey_entry,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_token,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_oauth_token,
        methods: &[Method::POST],
        access: Access::Public,
    },
    Rule {
        matches: is_docs,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_avatar,
        methods: &[Method::GET],
        access: Access::Public,
    },
    Rule {
        matches: is_health,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_well_known,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_liveness,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_batch,
        methods: &[Method::POST],
        access: Access::Role(ROLE_SERVICE),
    },
    Rule {
        matches: is_graphql,
        methods: &[],
        access: Access::Public,
    },
    Rule {
        matches: is_api,
        methods: &[],
        access: Access::Role(ROLE_USER),
    },
    Rule {
        matches: is_authorize,
        methods: &[],
        access: Access::Authenticated,
    },
];

/// What the path of a request demands; a path no rule names demands nothing.
fn required(method: &Method, path: &str) -> Access {
    ACCESS_CONTROL
        .iter()
        .find(|rule| rule.applies(method, path))
        .map_or(Access::Public, |rule| rule.access)
}

/// Whether the service answers 401 to a request to the path that has no token.
#[cfg(test)]
pub(crate) fn needs_a_token(method: &Method, path: &str) -> bool {
    required(method, path) != Access::Public
}

/// Whether a request to the path is never authenticated.
fn skips_authentication(method: &Method, path: &str) -> bool {
    UNAUTHENTICATED
        .iter()
        .any(|rule| rule.applies(method, path))
}

/// The access token of the request: the bearer, else the cookie.
fn extract_token(headers: &HeaderMap) -> Option<String> {
    bearer(headers).or_else(|| cookie(headers))
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    value
        .strip_prefix(BEARER_PREFIX)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

/// The access token of the auth cookie, read over every `Cookie` header as the authentication
/// does; the rate limiters use it too, so they see the caller that the authentication sees.
pub(crate) fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|header| header.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, value)| *name == AUTH_COOKIE && !value.is_empty())
        .map(|(_, value)| value.to_owned())
}

/// The 401 document with its challenge.
pub(crate) fn unauthorized() -> Response {
    let mut response = Problem::blank(StatusCode::UNAUTHORIZED)
        .with_detail(AUTHENTICATION_REQUIRED)
        .into_response();
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// The 403 document.
fn forbidden() -> Response {
    Problem::new(StatusCode::FORBIDDEN)
        .with_detail(ACCESS_DENIED)
        .into_response()
}

/// Who the request says it is.
enum Identity {
    /// No token was presented, or the path is never authenticated.
    Anonymous,
    /// The token of the request verified.
    Known(Principal),
    /// A token was presented and refused.
    Rejected,
}

/// The token of a request to a path that is authenticated.
fn presented_token(request: &Request) -> Option<String> {
    if skips_authentication(request.method(), request.uri().path()) {
        None
    } else {
        extract_token(request.headers())
    }
}

fn identify(verifier: &dyn AccessTokenVerifier, request: &Request) -> Identity {
    let Some(token) = presented_token(request) else {
        return Identity::Anonymous;
    };
    verifier.verify(&token).map_or_else(
        |rejection| {
            tracing::debug!(%rejection, "access token rejected");
            Identity::Rejected
        },
        Identity::Known,
    )
}

/// Authenticates the request and enforces the access of its path.
///
/// The principal of a verified token travels in the extensions of the request; read it with
/// [`Authenticated`].
pub async fn authenticate(
    State(verifier): State<Arc<dyn AccessTokenVerifier>>,
    mut request: Request,
    next: Next,
) -> Response {
    let principal = match identify(verifier.as_ref(), &request) {
        Identity::Anonymous => None,
        Identity::Known(principal) => Some(principal),
        Identity::Rejected => return unauthorized(),
    };
    let required = required(request.method(), request.uri().path());
    if let Some(response) = deny(required, principal.as_ref()) {
        return response;
    }
    if let Some(principal) = principal {
        request.extensions_mut().insert(principal);
    }
    next.run(request).await
}

/// The answer that refuses the request, or `None` when it may go on: 401 for nobody, 403 for
/// somebody without the role.
fn deny(access: Access, principal: Option<&Principal>) -> Option<Response> {
    let held = match (access, principal) {
        (Access::Public, _) => return None,
        (_, None) => return Some(unauthorized()),
        (Access::Authenticated, Some(_)) => true,
        (Access::Role(role), Some(principal)) => principal.has_role(role),
    };
    (!held).then(forbidden)
}

/// The principal that [`authenticate`] verified: a handler that takes it answers 401 without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authenticated(pub Principal);

impl<S: Send + Sync> FromRequestParts<S> for Authenticated {
    type Rejection = Response;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(
            parts
                .extensions
                .get::<Principal>()
                .cloned()
                .map(Self)
                .ok_or_else(unauthorized),
        )
    }
}

#[cfg(test)]
mod tests;
