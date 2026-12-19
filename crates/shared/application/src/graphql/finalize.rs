//! The last touch of every GraphQL response: translated messages, no suggestions.

use std::any::TypeId;
use std::sync::{Arc, OnceLock};

use async_graphql::extensions::{
    Extension, ExtensionContext, ExtensionFactory, NextPrepareRequest, NextRequest,
};
use async_graphql::{Request, Response, ServerError, ServerResult};
use async_trait::async_trait;
use shared_domain::{Domain, Locale, Translator};

use super::error::violations_value;
use crate::http::Problem;
use crate::http::render::localize;

/// Deepest query accepted.
pub const MAX_DEPTH: usize = 20;
/// Most complex query accepted.
pub const MAX_COMPLEXITY: usize = 500;

const SUGGESTION: &str = "Did you mean";
/// The messages of the limits of the engine, and what the PHP service answers for them.
const TOO_DEEP: &str = "Query is nested too deep.";
const TOO_COMPLEX: &str = "Query is too complex.";
const KEY_INTERNAL: &str = "error.internal";

/// Extension factory that translates the messages of the errors that come from a problem.
///
/// The language is the `Locale` of the request data, the catalogue the `Arc<dyn Translator>` of
/// the schema data. Every "Did you mean" suggestion that would reveal the schema is cut.
#[derive(Debug, Clone, Copy, Default)]
pub struct Finalize;

impl ExtensionFactory for Finalize {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(Instance::default())
    }
}

/// The extension of one request; it remembers the locale the request came with.
#[derive(Debug, Default)]
struct Instance {
    locale: OnceLock<Locale>,
}

#[async_trait]
impl Extension for Instance {
    async fn prepare_request(
        &self,
        context: &ExtensionContext<'_>,
        request: Request,
        next: NextPrepareRequest<'_>,
    ) -> ServerResult<Request> {
        if let Some(locale) = request
            .data
            .get(&TypeId::of::<Locale>())
            .and_then(|data| data.downcast_ref::<Locale>())
        {
            self.locale.get_or_init(|| *locale);
        }
        next.run(context, request).await
    }

    async fn request(&self, context: &ExtensionContext<'_>, next: NextRequest<'_>) -> Response {
        let mut response = next.run(context).await;
        let locale = self.locale.get().copied().unwrap_or_default();
        let translator = context.data_opt::<Arc<dyn Translator>>();
        for error in &mut response.errors {
            if let Some(translator) = translator {
                translate(error, locale, translator.as_ref());
            }
            strip_suggestion(&mut error.message);
            name_limit(&mut error.message);
        }
        response
    }
}

fn translate(error: &mut ServerError, locale: Locale, translator: &dyn Translator) {
    let Some(problem) = error
        .source
        .as_ref()
        .and_then(|source| source.downcast_ref::<Problem>())
        .cloned()
    else {
        return;
    };
    let server = problem.status >= 500;
    let problem = localize(problem, locale, translator);
    if server {
        error.message = translator.translate(locale, Domain::Messages, KEY_INTERNAL, &[]);
    } else if let Some(detail) = problem.detail {
        error.message = detail;
    }
    if !problem.violations.is_empty()
        && let Some(extensions) = error.extensions.as_mut()
    {
        extensions.set("violations", violations_value(&problem.violations));
    }
}

/// Words the refusal of a query over a limit as the PHP service does: it names the limit.
fn name_limit(message: &mut String) {
    *message = match message.as_str() {
        TOO_DEEP => format!("Max query depth should be {MAX_DEPTH}."),
        TOO_COMPLEX => format!("Max query complexity should be {MAX_COMPLEXITY}."),
        _ => return,
    };
}

fn strip_suggestion(message: &mut String) {
    if let Some(at) = message.find(SUGGESTION) {
        message.truncate(at);
        message.truncate(message.trim_end().len());
    }
}

#[cfg(test)]
mod tests;
