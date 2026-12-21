//! What the limiters need to know of a request, and of the caller behind it.

use std::sync::Arc;

use super::payload;
use super::text::{base64_decode, percent_decode};

/// The parts of a request that decide which limiters apply. `path` and `query` are as they came
/// on the wire (percent-encoded); every other member is the text of its header or of the body.
#[derive(Debug, Clone, Copy)]
pub struct RequestFacts<'a> {
    /// The HTTP method.
    pub method: &'a str,
    /// The path, still percent-encoded.
    pub path: &'a str,
    /// The query string, without the `?`.
    pub query: &'a str,
    /// The `Content-Type` header, or an empty text.
    pub content_type: &'a str,
    /// The `Authorization` header, or an empty text.
    pub authorization: &'a str,
    /// The value of the `__Host-auth_token` cookie, or an empty text.
    pub auth_cookie: &'a str,
    /// The body as text.
    pub body: &'a str,
    /// The address of the client, `0.0.0.0` when unknown.
    pub client_ip: &'a str,
}

impl RequestFacts<'_> {
    /// The upper-case method.
    #[must_use]
    pub fn method(&self) -> String {
        self.method.to_ascii_uppercase()
    }

    /// The decoded path (`rawurldecode`), the text the route matchers read.
    #[must_use]
    pub fn decoded_path(&self) -> String {
        percent_decode(self.path)
    }
}

/// Decides who a bearer token belongs to.
pub trait BearerIdentity: std::fmt::Debug + Send + Sync {
    /// The subject of `token` when it is a valid access token (issuer, audience, validity window
    /// and subject checked), `None` otherwise.
    fn subject(&self, token: &str) -> Option<String>;
}

/// An identity check that knows nobody: every request is anonymous.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoIdentity;

impl BearerIdentity for NoIdentity {
    fn subject(&self, _token: &str) -> Option<String> {
        None
    }
}

/// The user behind a pending two-factor session.
#[async_trait::async_trait]
pub trait PendingSessions: std::fmt::Debug + Send + Sync {
    /// The id of the user whose sign-in waits for the second factor in `session_id`.
    async fn user_of(&self, session_id: &str) -> Option<String>;
}

/// No pending sessions are known: the per-user two-factor limiter never applies.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPendingSessions;

#[async_trait::async_trait]
impl PendingSessions for NoPendingSessions {
    async fn user_of(&self, _session_id: &str) -> Option<String> {
        None
    }
}

/// The values of a request that its identity gives: the caller, the client, the sign-in e-mail.
#[derive(Debug, Clone)]
pub struct Callers {
    identity: Arc<dyn BearerIdentity>,
}

impl Callers {
    /// Callers known through `identity`.
    #[must_use]
    pub fn new(identity: Arc<dyn BearerIdentity>) -> Self {
        Self { identity }
    }

    /// The subject of the valid access token of the request, from the bearer header or the cookie.
    #[must_use]
    pub fn subject(&self, facts: &RequestFacts<'_>) -> Option<String> {
        let token = bearer_token(facts.authorization)
            .or_else(|| (!facts.auth_cookie.is_empty()).then_some(facts.auth_cookie))?;
        self.identity
            .subject(token)
            .filter(|subject| !subject.is_empty())
    }

    /// Whether the request carries a valid access token.
    #[must_use]
    pub fn is_authenticated(&self, facts: &RequestFacts<'_>) -> bool {
        self.subject(facts).is_some()
    }
}

/// The token of `Bearer <token>`: the keyword in any case, then white space, then the token.
fn bearer_token(header: &str) -> Option<&str> {
    let (keyword, rest) = header.split_at_checked(6)?;
    if !keyword.eq_ignore_ascii_case("bearer") || !rest.starts_with(char::is_whitespace) {
        return None;
    }
    rest.split_whitespace().next()
}

/// The OAuth client of the request, as the token endpoint reads it.
///
/// It is the trimmed top-level `client_id` of the body, else the user of the `Basic` credentials,
/// else `anonymous`. A `client_id` nested in the body is not the one the endpoint authenticates,
/// so it is not read.
#[must_use]
pub fn client_id(facts: &RequestFacts<'_>) -> String {
    payload::resolve_top_level(facts.body, &["client_id"])
        .map(|client| client.trim().to_owned())
        .filter(|client| !client.is_empty())
        .or_else(|| basic_user(facts.authorization))
        .unwrap_or_else(|| "anonymous".to_owned())
}

fn basic_user(header: &str) -> Option<String> {
    let scheme = header.get(..6)?;
    if !scheme.eq_ignore_ascii_case("basic ") {
        return None;
    }
    let decoded = String::from_utf8_lossy(&base64_decode(header.get(6..)?)?).into_owned();
    let (user, _password) = decoded.split_once(':')?;
    (!user.is_empty()).then(|| user.to_owned())
}

/// The sign-in e-mail at the top level of the body, trimmed and lower-cased: the one the sign-in
/// handlers read, so the limiter counts the address that is authenticated.
#[must_use]
pub fn top_level_email(facts: &RequestFacts<'_>) -> Option<String> {
    payload::resolve_top_level(facts.body, &["email"]).map(|email| normalised(&email))
}

fn normalised(email: &str) -> String {
    email.trim().to_lowercase()
}

/// The id of the pending two-factor session: at the top level of the body, else in
/// `variables.input`.
#[must_use]
pub fn pending_session_id(facts: &RequestFacts<'_>) -> Option<String> {
    const KEYS: [&str; 2] = ["pendingSessionId", "pending_session_id"];
    payload::resolve_top_level(facts.body, &KEYS)
        .or_else(|| payload::resolve_nested(facts.body, &["variables", "input"], &KEYS))
}

#[cfg(test)]
mod tests;
