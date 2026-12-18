//! The errors of the token endpoint, with the status, code, message and hint of League's
//! `OAuthServerException`.

use oauth_domain::repository::OAuthStoreError;

use super::access_token::SigningFailed;

const INVALID_REQUEST_MESSAGE: &str = "The request is missing a required parameter, includes an \
    invalid parameter value, includes a parameter more than once, or is otherwise malformed.";
const INVALID_CLIENT_MESSAGE: &str = "Client authentication failed";
const UNSUPPORTED_GRANT_MESSAGE: &str =
    "The authorization grant type is not supported by the authorization server.";
const UNSUPPORTED_GRANT_HINT: &str = "Check that all required parameters have been provided";
const INVALID_SCOPE_MESSAGE: &str = "The requested scope is invalid, unknown, or malformed";
const NO_SCOPE_HINT: &str = "Specify a scope in the request or set a default scope";
const INVALID_GRANT_MESSAGE: &str = "The provided authorization grant (e.g., authorization code, \
    resource owner credentials) or refresh token is invalid, expired, revoked, does not match the \
    redirection URI used in the authorization request, or was issued to another client.";
const INVALID_REFRESH_TOKEN_MESSAGE: &str = "The refresh token is invalid.";
const ACCESS_DENIED_MESSAGE: &str =
    "The resource owner or authorization server denied the request.";

/// An error that RFC 6749 defines: the client gets its code, message and hint.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{error}: {message}")]
pub struct OAuthError {
    status: u16,
    error: &'static str,
    message: &'static str,
    hint: Option<String>,
    redirect: Option<String>,
}

impl OAuthError {
    /// `invalid_request`: the parameter `parameter` is missing or malformed.
    #[must_use]
    pub fn invalid_request(parameter: &str) -> Self {
        Self {
            status: 400,
            error: "invalid_request",
            message: INVALID_REQUEST_MESSAGE,
            hint: Some(format!("Check the `{parameter}` parameter")),
            redirect: None,
        }
    }

    /// `invalid_client`: the client is unknown, inactive, not allowed the grant, or failed to
    /// authenticate. Every cause answers alike.
    #[must_use]
    pub const fn invalid_client() -> Self {
        Self {
            status: 401,
            error: "invalid_client",
            message: INVALID_CLIENT_MESSAGE,
            hint: None,
            redirect: None,
        }
    }

    /// `unsupported_grant_type`.
    #[must_use]
    pub fn unsupported_grant_type() -> Self {
        Self {
            status: 400,
            error: "unsupported_grant_type",
            message: UNSUPPORTED_GRANT_MESSAGE,
            hint: Some(UNSUPPORTED_GRANT_HINT.to_owned()),
            redirect: None,
        }
    }

    /// `invalid_scope`: `scope` is unknown or not allowed to the client; an empty `scope` asks
    /// for one to be given.
    #[must_use]
    pub fn invalid_scope(scope: &str) -> Self {
        let hint = if scope.is_empty() {
            NO_SCOPE_HINT.to_owned()
        } else {
            format!("Check the `{}` scope", escape_html(scope))
        };
        Self {
            status: 400,
            error: "invalid_scope",
            message: INVALID_SCOPE_MESSAGE,
            hint: Some(hint),
            redirect: None,
        }
    }

    /// `invalid_request` with the hint `hint` instead of the one that names the parameter.
    #[must_use]
    pub fn invalid_request_hint(hint: &str) -> Self {
        Self {
            status: 400,
            error: "invalid_request",
            message: INVALID_REQUEST_MESSAGE,
            hint: Some(hint.to_owned()),
            redirect: None,
        }
    }

    /// `invalid_grant`: the code or the token is unknown, expired, revoked, issued to another
    /// client, or does not match the request; `hint` says which.
    #[must_use]
    pub fn invalid_grant(hint: &str) -> Self {
        Self {
            status: 400,
            error: "invalid_grant",
            message: INVALID_GRANT_MESSAGE,
            hint: Some(hint.to_owned()),
            redirect: None,
        }
    }

    /// `invalid_grant` with the message of League's `invalidRefreshToken`: the refresh token
    /// cannot be opened, belongs to another client, has expired or was revoked; `hint` says
    /// which.
    #[must_use]
    pub fn invalid_refresh_token(hint: &str) -> Self {
        Self {
            status: 400,
            error: "invalid_grant",
            message: INVALID_REFRESH_TOKEN_MESSAGE,
            hint: Some(hint.to_owned()),
            redirect: None,
        }
    }

    /// `access_denied`: the resource owner or the server refused the authorization request;
    /// the answer is a redirect to `redirect`.
    #[must_use]
    pub fn access_denied(hint: &str, redirect: String) -> Self {
        Self {
            status: 401,
            error: "access_denied",
            message: ACCESS_DENIED_MESSAGE,
            hint: Some(hint.to_owned()),
            redirect: Some(redirect),
        }
    }

    /// The same error, answered as a redirect to `redirect` (the base URI, with its `state`).
    #[must_use]
    pub fn with_redirect(mut self, redirect: String) -> Self {
        self.redirect = Some(redirect);
        self
    }

    /// The URI the error is answered with, when it is a redirect.
    #[must_use]
    pub fn redirect(&self) -> Option<&str> {
        self.redirect.as_deref()
    }

    /// The HTTP status.
    #[must_use]
    pub const fn status(&self) -> u16 {
        self.status
    }

    /// The `error` code.
    #[must_use]
    pub const fn error(&self) -> &'static str {
        self.error
    }

    /// The message, which is `error_description` and `message` on the wire.
    #[must_use]
    pub const fn message(&self) -> &'static str {
        self.message
    }

    /// The hint, when there is one.
    #[must_use]
    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }
}

/// Why the token endpoint did not issue a token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// An RFC 6749 error, answered as such.
    #[error(transparent)]
    OAuth(#[from] OAuthError),
    /// The store or the signer failed; the client gets the generic 500 problem.
    #[error("the token endpoint could not answer")]
    Unavailable,
    /// The signer failed; answered like [`Self::Unavailable`], with the cause kept for the log.
    #[error("the token endpoint could not answer")]
    Signing(#[source] SigningFailed),
}

impl From<OAuthStoreError> for TokenError {
    fn from(_error: OAuthStoreError) -> Self {
        Self::Unavailable
    }
}

/// PHP's `htmlspecialchars($text, ENT_QUOTES, 'UTF-8', false)`: the five characters become
/// entities, and an `&` that already starts an entity stays.
fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (index, character) in text.char_indices() {
        match character {
            '&' if starts_entity(text.get(index..).unwrap_or_default()) => escaped.push('&'),
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#039;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Whether `text` begins with `&name;`, `&#123;` or `&#x1F;`.
fn starts_entity(text: &str) -> bool {
    let Some((name, _)) = text.strip_prefix('&').and_then(|rest| rest.split_once(';')) else {
        return false;
    };
    let all =
        |text: &str, digit: fn(&char) -> bool| !text.is_empty() && text.chars().all(|c| digit(&c));
    name.strip_prefix('#').map_or_else(
        || all(name, char::is_ascii_alphanumeric),
        |number| {
            number.strip_prefix(['x', 'X']).map_or_else(
                || all(number, char::is_ascii_digit),
                |hex| all(hex, char::is_ascii_hexdigit),
            )
        },
    )
}

#[cfg(test)]
mod tests;
