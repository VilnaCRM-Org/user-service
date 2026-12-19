//! The representations of a user: JSON and JSON-LD.

use axum::Json;
use axum::http::header::{ACCEPT, CONTENT_TYPE, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::Problem;
use utoipa::ToSchema;

use crate::query::get_user::UserView;

/// The IRI prefix of a user.
pub const USER_IRI: &str = "/api/users";

/// The JSON-LD context of the user resource.
pub const USER_CONTEXT: &str = "/api/contexts/User";

const JSON: &str = "application/json";
const JSON_LD: &str = "application/ld+json";

/// The fields of a user that every operation shows (the `output` group).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserOutput {
    /// The identifier.
    pub id: String,
    /// The e-mail address.
    pub email: String,
    /// The initials.
    pub initials: String,
    /// Whether the address is confirmed.
    pub confirmed: bool,
    /// Whether the account has a password set (false for social sign-in only accounts).
    pub has_password: bool,
    /// The address that awaits confirmation.
    #[schema(required = true)]
    pub pending_email: Option<String>,
    /// Whether two-factor authentication is on; shown to the owner only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub two_factor_enabled: Option<bool>,
    /// The public URL of the avatar.
    #[schema(required = true)]
    pub avatar_url: Option<String>,
}

/// The user as its owner reads it: the fields of [`UserOutput`], and `twoFactorEnabled` is always
/// there. It documents the operations that only the owner can call.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OwnUserOutput {
    /// The identifier.
    id: String,
    /// The e-mail address.
    email: String,
    /// The initials.
    initials: String,
    /// Whether the address is confirmed.
    confirmed: bool,
    /// Whether the account has a password set (false for social sign-in only accounts).
    has_password: bool,
    /// The address that awaits confirmation.
    #[schema(required = true)]
    pending_email: Option<String>,
    /// Whether two-factor authentication is on.
    #[schema(required = true, nullable = false)]
    two_factor_enabled: Option<bool>,
    /// The public URL of the avatar.
    #[schema(required = true)]
    avatar_url: Option<String>,
}

impl From<&UserView> for UserOutput {
    fn from(view: &UserView) -> Self {
        Self {
            id: view.id.clone(),
            email: view.email.clone(),
            initials: view.initials.clone(),
            confirmed: view.confirmed,
            has_password: view.has_password,
            pending_email: view.pending_email.clone(),
            two_factor_enabled: view.two_factor_enabled,
            avatar_url: view.avatar_url.clone(),
        }
    }
}

/// A JSON-LD resource: the fields with their `@id` and `@type`, and the `@context` of a document.
#[derive(Debug, Serialize)]
pub struct LdUser<'a> {
    #[serde(rename = "@context", skip_serializing_if = "Option::is_none")]
    context: Option<&'static str>,
    #[serde(rename = "@id")]
    iri: String,
    #[serde(rename = "@type")]
    kind: &'static str,
    #[serde(flatten)]
    fields: &'a UserOutput,
}

impl<'a> LdUser<'a> {
    /// The resource as a member of a collection: without a context.
    #[must_use]
    pub fn member(fields: &'a UserOutput) -> Self {
        Self {
            context: None,
            iri: format!("{USER_IRI}/{}", fields.id),
            kind: "User",
            fields,
        }
    }

    /// The resource as a document of its own.
    #[must_use]
    pub fn document(fields: &'a UserOutput) -> Self {
        Self {
            context: Some(USER_CONTEXT),
            ..Self::member(fields)
        }
    }
}

/// The representation that the client asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `application/json`, the first format of the service.
    Json,
    /// `application/ld+json`, with Hydra.
    JsonLd,
}

impl Format {
    /// The formats in the order of preference of the service.
    const ALL: [Self; 2] = [Self::Json, Self::JsonLd];

    /// The media type of the format.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Json => JSON,
            Self::JsonLd => JSON_LD,
        }
    }

    fn accepts(self, range: &str) -> bool {
        let media_type = self.media_type();
        range == media_type
            || range == "*/*"
            || range == "application/*"
            || (range == "*/json" && self == Self::Json)
    }

    /// The format of the `Accept` header: the range of the highest quality that names a format
    /// wins, a tie goes to the range that comes first, and no header means JSON.
    ///
    /// # Errors
    ///
    /// The 406 problem when no range of the header names a format of the service.
    pub fn negotiate(headers: &HeaderMap) -> Result<Self, Problem> {
        let accept = headers
            .get_all(ACCEPT)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect::<Vec<_>>()
            .join(",");
        if accept.trim().is_empty() {
            return Ok(Self::Json);
        }
        let mut ranges = ranges(&accept);
        ranges.sort_by(|left, right| right.1.total_cmp(&left.1));
        ranges
            .iter()
            .find_map(|(range, _quality)| {
                Self::ALL.into_iter().find(|format| format.accepts(range))
            })
            .ok_or_else(|| not_acceptable(&accept))
    }

    /// The response of one user.
    #[must_use]
    pub fn item(self, view: &UserView) -> Response {
        let fields = UserOutput::from(view);
        match self {
            Self::Json => self.respond(&fields),
            Self::JsonLd => self.respond(&LdUser::document(&fields)),
        }
    }

    /// The `Content-Type` of a response in this format.
    const fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json; charset=utf-8",
            Self::JsonLd => "application/ld+json; charset=utf-8",
        }
    }

    /// The 200 response with `body` in this format.
    #[must_use]
    pub fn respond<T: Serialize>(self, body: &T) -> Response {
        let mut response = Json(body).into_response();
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(self.content_type()));
        headers.insert(VARY, HeaderValue::from_static("Accept"));
        response
    }
}

/// The media ranges of an `Accept` header with their quality; a range of quality 0 is left out.
fn ranges(accept: &str) -> Vec<(String, f32)> {
    accept
        .split(',')
        .filter_map(|element| {
            let mut parts = element.split(';');
            let range = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
            let quality = parts
                .filter_map(|parameter| parameter.trim().strip_prefix("q="))
                .find_map(|value| value.trim().parse::<f32>().ok())
                .unwrap_or(1.0);
            (!range.is_empty() && quality > 0.0).then_some((range, quality))
        })
        .collect()
}

fn not_acceptable(accept: &str) -> Problem {
    Problem::new(StatusCode::NOT_ACCEPTABLE).with_detail(format!(
        "Requested format \"{accept}\" is not supported. Supported MIME types are \"{JSON}\", \"{JSON_LD}\"."
    ))
}

#[cfg(test)]
mod tests;
