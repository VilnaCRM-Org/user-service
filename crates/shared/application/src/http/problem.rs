//! The `application/problem+json` document and its conversions (AD-06).

use std::time::Duration;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::ser::{SerializeStruct as _, Serializer};
use shared_domain::{Arg, BusError, error_chain};
use utoipa::ToSchema;
use validator::{ValidationErrors, ValidationErrorsKind};

/// Media type of every error response.
pub const PROBLEM_CONTENT_TYPE: &str = "application/problem+json";
/// `type` of a problem whose status says everything.
pub const TYPE_BLANK: &str = "about:blank";
/// `type` of a failed health check.
pub const TYPE_DEPENDENCY_UNAVAILABLE: &str = "/problems/dependency-unavailable";
/// `title` of every problem API Platform renders.
pub const TITLE_ERROR: &str = "An error occurred";

const DETAIL_REQUEST: &str = "The request could not be understood.";
const DETAIL_INVALID_JSON: &str = "Invalid JSON body.";
const DETAIL_CONTENT_TYPE: &str = "The content type of the request is not supported.";
const KEY_NOT_FOUND: &str = "error.not.found.http";

/// One violated constraint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    /// Wire name of the invalid field.
    pub property_path: String,
    /// Human-readable explanation.
    pub message: String,
    /// Stable code of the violated constraint; `null` for a violation that has none, as PHP.
    pub code: Option<String>,
}

/// One dependency that did not answer its probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct DependencyFailure {
    /// `database`, `cache` or `message_broker`.
    pub dependency: String,
    /// Failure message of the probe.
    pub message: String,
}

/// The catalogue entry that gives a problem its text in the language of the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    /// Key in the `messages` domain.
    pub key: &'static str,
    /// Values of the placeholders of the entry.
    pub args: Vec<(&'static str, Arg)>,
    /// Whether the title is the translated text as well as the detail.
    pub title_too: bool,
}

/// What a problem carries besides its document, boxed to keep `Problem` small; read it through
/// the methods of [`Problem`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Extra {
    translation: Option<Translation>,
    code: Option<&'static str>,
    published: bool,
    retry_after: Option<Duration>,
    title: Option<String>,
}

/// An RFC 9457 problem document in the shape API Platform renders.
#[derive(Debug, Clone, PartialEq, Eq, ToSchema)]
pub struct Problem {
    /// `/errors/{status}`, `about:blank` or another relative URI reference.
    #[schema(value_type = String)]
    pub r#type: &'static str,
    /// `An error occurred`, or the canonical text the PHP listeners gave.
    #[schema(value_type = String)]
    pub title: &'static str,
    /// HTTP status code.
    #[schema(minimum = 100, maximum = 599)]
    pub status: u16,
    /// Explanation specific to this occurrence; a document without one is served with the reason
    /// phrase of its status, so that every document carries it, as the PHP contract documents.
    #[schema(required = true, value_type = String)]
    pub detail: Option<String>,
    /// Violated constraints of a 422; absent from every other document.
    #[schema(required = false)]
    pub violations: Vec<Violation>,
    /// Failed probes, for `/problems/dependency-unavailable`; absent from every other document.
    #[schema(required = false)]
    pub failures: Vec<DependencyFailure>,
    /// The stable code of the error, for the errors that a client shows in its own words; absent
    /// from every other document.
    #[schema(rename = "code", value_type = Option<String>, required = false)]
    pub extra: Option<Box<Extra>>,
}

impl Serialize for Problem {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut document = serializer.serialize_struct("Problem", 7)?;
        document.serialize_field("type", self.r#type)?;
        document.serialize_field("title", self.displayed_title())?;
        document.serialize_field("status", &self.status)?;
        document.serialize_field("detail", &self.displayed_detail())?;
        if !self.violations.is_empty() {
            document.serialize_field("violations", &self.violations)?;
        }
        if !self.failures.is_empty() {
            document.serialize_field("failures", &self.failures)?;
        }
        if let Some(code) = self.public_code() {
            document.serialize_field("code", code)?;
        }
        document.end()
    }
}

/// The problem document of a 422, as the contract documents it: the violations are always there.
#[derive(Debug, Serialize, ToSchema)]
pub struct ValidationProblem {
    /// `/errors/422`.
    pub r#type: String,
    /// `An error occurred`.
    pub title: String,
    /// `422`.
    #[schema(minimum = 100, maximum = 599)]
    pub status: u16,
    /// One `path: message` line per violation.
    pub detail: String,
    /// The violated constraints, sorted by property path.
    pub violations: Vec<Violation>,
}

/// The `type` of `/errors/{status}` for the statuses the service answers with.
#[must_use]
pub const fn error_type(status: u16) -> &'static str {
    match status {
        400 => "/errors/400",
        401 => "/errors/401",
        403 => "/errors/403",
        404 => "/errors/404",
        405 => "/errors/405",
        406 => "/errors/406",
        409 => "/errors/409",
        410 => "/errors/410",
        413 => "/errors/413",
        415 => "/errors/415",
        422 => "/errors/422",
        423 => "/errors/423",
        428 => "/errors/428",
        429 => "/errors/429",
        500 => "/errors/500",
        501 => "/errors/501",
        502 => "/errors/502",
        503 => "/errors/503",
        504 => "/errors/504",
        _ => TYPE_BLANK,
    }
}

impl Problem {
    /// The problem `/errors/{status}` titled `An error occurred`, with no detail.
    #[must_use]
    pub const fn new(status: StatusCode) -> Self {
        Self {
            r#type: error_type(status.as_u16()),
            title: TITLE_ERROR,
            status: status.as_u16(),
            detail: None,
            violations: Vec::new(),
            failures: Vec::new(),
            extra: None,
        }
    }

    fn extra_mut(&mut self) -> &mut Extra {
        self.extra.get_or_insert_with(Box::default)
    }

    /// The translation of the detail, while it is not rendered yet.
    #[must_use]
    pub fn translation(&self) -> Option<&Translation> {
        self.extra
            .as_ref()
            .and_then(|extra| extra.translation.as_ref())
    }

    /// The stable GraphQL `extensions.code` of the error, when it has one.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        self.extra.as_ref().and_then(|extra| extra.code)
    }

    /// The code that the document itself carries as `code`; `None` for the errors whose code only
    /// GraphQL shows.
    #[must_use]
    pub fn public_code(&self) -> Option<&'static str> {
        self.extra
            .as_ref()
            .filter(|extra| extra.published)
            .and_then(|extra| extra.code)
    }

    /// The title as it is rendered: the translated one when there is one.
    #[must_use]
    pub fn displayed_title(&self) -> &str {
        self.extra
            .as_ref()
            .and_then(|extra| extra.title.as_deref())
            .unwrap_or(self.title)
    }

    /// The detail as it is rendered: the one that was set, else the reason phrase of the status.
    #[must_use]
    pub fn displayed_detail(&self) -> &str {
        self.detail.as_deref().unwrap_or_else(|| {
            StatusCode::from_u16(self.status)
                .ok()
                .and_then(|status| status.canonical_reason())
                .unwrap_or("Unknown")
        })
    }

    /// The problem with its title replaced by the rendered text.
    #[must_use]
    pub fn with_title(mut self, title: String) -> Self {
        self.extra_mut().title = Some(title);
        self
    }

    /// The problem without its translation: the text is final.
    #[must_use]
    pub fn without_translation(mut self) -> Self {
        if let Some(extra) = self.extra.as_mut() {
            extra.translation = None;
        }
        self
    }

    /// The problem `/errors/{status}` with a title of its own, as the PHP listeners render them.
    #[must_use]
    pub fn titled(status: StatusCode, title: &'static str) -> Self {
        Self {
            title,
            ..Self::new(status)
        }
    }

    /// A problem of type `about:blank` whose title is the canonical reason of `status`.
    #[must_use]
    pub fn blank(status: StatusCode) -> Self {
        Self {
            r#type: TYPE_BLANK,
            title: status.canonical_reason().unwrap_or("Unknown"),
            ..Self::new(status)
        }
    }

    /// The same problem with `detail` set.
    #[must_use]
    pub fn with_detail<D: Into<String>>(self, detail: D) -> Self {
        Self {
            detail: Some(detail.into()),
            ..self
        }
    }

    /// The same problem with a GraphQL error code.
    #[must_use]
    pub fn with_code(mut self, code: &'static str) -> Self {
        self.extra_mut().code = Some(code);
        self
    }

    /// The same problem with an error code that GraphQL and the document itself carry.
    #[must_use]
    pub fn with_public_code(self, code: &'static str) -> Self {
        let mut problem = self.with_code(code);
        problem.extra_mut().published = true;
        problem
    }

    /// The same problem, whose response tells the client in `Retry-After` how long to wait.
    #[must_use]
    pub fn with_retry_after(mut self, wait: Duration) -> Self {
        self.extra_mut().retry_after = Some(wait);
        self
    }

    /// A problem whose detail is the catalogue entry `key`, rendered in the language of the
    /// request; until it is rendered the detail is the key itself.
    #[must_use]
    pub fn translated(
        status: StatusCode,
        key: &'static str,
        args: Vec<(&'static str, Arg)>,
    ) -> Self {
        let mut problem = Self::new(status).with_detail(key);
        problem.extra_mut().translation = Some(Translation {
            key,
            args,
            title_too: false,
        });
        problem
    }

    /// The 404 problem of a missing resource; title and detail are `error.not.found.http`.
    #[must_use]
    pub fn not_found() -> Self {
        let mut problem = Self::new(StatusCode::NOT_FOUND).with_detail(KEY_NOT_FOUND);
        problem.title = KEY_NOT_FOUND;
        problem.extra_mut().translation = Some(Translation {
            key: KEY_NOT_FOUND,
            args: Vec::new(),
            title_too: true,
        });
        problem
    }

    /// The 413 problem of a body above its limit.
    #[must_use]
    pub fn too_large() -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE).with_detail("Request body too large.")
    }

    /// The 422 problem that lists `violations` sorted by property path, then by code; the detail
    /// has one `path: message` line per violation.
    #[must_use]
    pub fn validation_failed(mut violations: Vec<Violation>) -> Self {
        violations.sort_by(|left, right| {
            left.property_path
                .cmp(&right.property_path)
                .then_with(|| left.code.cmp(&right.code))
        });
        Self {
            detail: Some(violation_lines(&violations)),
            violations,
            ..Self::new(StatusCode::UNPROCESSABLE_ENTITY)
        }
    }

    /// The 500 problem that lists the failed probes; the detail joins their messages with `; `.
    #[must_use]
    pub fn dependency_unavailable(failures: Vec<DependencyFailure>) -> Self {
        let detail = failures
            .iter()
            .map(|failure| failure.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        Self {
            r#type: TYPE_DEPENDENCY_UNAVAILABLE,
            failures,
            ..Self::new(StatusCode::INTERNAL_SERVER_ERROR).with_detail(detail)
        }
    }

    /// The 500 problem without detail; the error chain of `cause` is logged once at `ERROR`.
    #[must_use]
    pub fn internal(cause: &(dyn std::error::Error + 'static)) -> Self {
        log_request_failed(&error_chain(cause));
        Self::new(StatusCode::INTERNAL_SERVER_ERROR)
    }

    /// The problem of an axum rejection: its status with a fixed text, or the internal problem
    /// when the rejection reports a server error; the text of axum never reaches the client.
    fn rejection(
        status: StatusCode,
        detail: &str,
        cause: &(dyn std::error::Error + 'static),
    ) -> Self {
        if status.is_server_error() {
            Self::internal(cause)
        } else if status == StatusCode::PAYLOAD_TOO_LARGE {
            Self::too_large()
        } else {
            Self::new(status).with_detail(detail)
        }
    }

    /// The response with this document as it is, with no text left to translate.
    #[must_use]
    pub fn plain_response(&self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = (status, Json(self)).into_response();
        response
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static(PROBLEM_CONTENT_TYPE));
        response
    }
}

/// One `path: message` line per violation, the detail API Platform gives a 422.
#[must_use]
pub fn violation_lines(violations: &[Violation]) -> String {
    violations
        .iter()
        .map(|violation| format!("{}: {}", violation.property_path, violation.message))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whole seconds, rounded up and at least one, as the `Retry-After` header names them.
fn retry_after_seconds(wait: Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
        .max(1)
}

fn log_request_failed(error: &str) {
    tracing::error!(error = %error, "request failed");
}

impl IntoResponse for Problem {
    /// The plain response; a problem with text to translate also travels in the extensions of
    /// the response for [`render_problems`](super::render::render_problems).
    fn into_response(self) -> Response {
        let retry_after = self.extra.as_ref().and_then(|extra| extra.retry_after);
        let mut response = self.plain_response();
        if self.translation().is_some() || !self.violations.is_empty() {
            response.extensions_mut().insert(self);
        }
        if let Some(wait) = retry_after {
            response
                .headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(retry_after_seconds(wait)));
        }
        response
    }
}

impl From<ValidationErrors> for Problem {
    fn from(errors: ValidationErrors) -> Self {
        let mut violations = Vec::new();
        collect_violations("", &errors, &mut violations);
        Self::validation_failed(violations)
    }
}

#[expect(
    clippy::iter_over_hash_type,
    reason = "the violations are sorted by `Problem::validation_failed`"
)]
fn collect_violations(prefix: &str, errors: &ValidationErrors, out: &mut Vec<Violation>) {
    for (field, kind) in errors.errors() {
        let path = format!("{prefix}{}", camel_case(field));
        match kind {
            ValidationErrorsKind::Field(failed) => out.extend(failed.iter().map(|error| {
                Violation {
                    property_path: path.clone(),
                    message: error
                        .message
                        .as_ref()
                        .map_or_else(|| error.code.to_string(), ToString::to_string),
                    code: Some(error.code.to_string()),
                }
            })),
            ValidationErrorsKind::Struct(nested) => {
                collect_violations(&format!("{path}."), nested, out);
            }
            ValidationErrorsKind::List(items) => {
                for (index, nested) in items {
                    collect_violations(&format!("{path}[{index}]."), nested, out);
                }
            }
        }
    }
}

fn camel_case(name: &str) -> String {
    let mut camel = String::with_capacity(name.len());
    let mut upper = false;
    for character in name.chars() {
        if character == '_' {
            upper = true;
        } else if upper {
            camel.extend(character.to_uppercase());
            upper = false;
        } else {
            camel.push(character);
        }
    }
    camel
}

impl From<JsonRejection> for Problem {
    fn from(rejection: JsonRejection) -> Self {
        let detail = if matches!(rejection, JsonRejection::MissingJsonContentType(_)) {
            DETAIL_CONTENT_TYPE
        } else if matches!(rejection, JsonRejection::JsonSyntaxError(_)) {
            DETAIL_INVALID_JSON
        } else {
            DETAIL_REQUEST
        };
        let status = match rejection.status() {
            StatusCode::UNPROCESSABLE_ENTITY => StatusCode::BAD_REQUEST,
            other => other,
        };
        Self::rejection(status, detail, &rejection)
    }
}

impl From<PathRejection> for Problem {
    fn from(rejection: PathRejection) -> Self {
        Self::rejection(rejection.status(), DETAIL_REQUEST, &rejection)
    }
}

impl From<QueryRejection> for Problem {
    fn from(rejection: QueryRejection) -> Self {
        Self::rejection(rejection.status(), DETAIL_REQUEST, &rejection)
    }
}

impl<E: std::error::Error + Into<Self> + 'static> From<BusError<E>> for Problem {
    fn from(error: BusError<E>) -> Self {
        match error {
            BusError::Handler(inner) => inner.into(),
            BusError::NotRegistered { .. } => Self::internal(&error),
        }
    }
}

#[cfg(test)]
mod tests;
