//! Renders the text of a problem in the language of the request.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::middleware::Next;
use axum::response::Response;
use shared_domain::{Arg, Domain, Locale, Translator};

use super::problem::{Problem, violation_lines};

/// The messages of the maximum-length rules, whose text names the limit of 255 characters.
const LENGTH_MESSAGES: [&str; 2] = ["length.max", "initials.invalid.length"];
/// The longest text that the maximum-length rules accept.
const LENGTH_LIMIT: i64 = 255;

/// The problem with its title, its detail and its violation messages translated.
///
/// A problem without a translation key keeps its text, a violation message that is not a key of
/// the `validators` domain stays as it is.
#[must_use]
pub fn localize(mut problem: Problem, locale: Locale, translator: &dyn Translator) -> Problem {
    if let Some(translation) = problem.translation().cloned() {
        let text =
            translator.translate(locale, Domain::Messages, translation.key, &translation.args);
        if translation.title_too {
            problem = problem.with_title(text.clone());
        }
        problem.detail = Some(text);
        problem = problem.without_translation();
    }
    if !problem.violations.is_empty() {
        for violation in &mut problem.violations {
            let limit = [("limit", Arg::Number(LENGTH_LIMIT))];
            let args: &[(&str, Arg)] = if LENGTH_MESSAGES.contains(&violation.message.as_str()) {
                &limit
            } else {
                &[]
            };
            violation.message =
                translator.translate(locale, Domain::Validators, &violation.message, args);
        }
        problem.detail = Some(violation_lines(&problem.violations));
    }
    problem
}

/// Replaces the body of a problem response by its translation; every other header is kept.
pub async fn render_problems(
    State(translator): State<Arc<dyn Translator>>,
    request: Request,
    next: Next,
) -> Response {
    let locale = request
        .extensions()
        .get::<Locale>()
        .copied()
        .unwrap_or_default();
    let mut response = next.run(request).await;
    let Some(problem) = response.extensions_mut().remove::<Problem>() else {
        return response;
    };
    let mut rendered = localize(problem, locale, translator.as_ref()).plain_response();
    for (name, value) in response.headers() {
        if name != CONTENT_LENGTH && name != CONTENT_TYPE {
            rendered.headers_mut().append(name, value.clone());
        }
    }
    rendered
}

#[cfg(test)]
mod tests;
