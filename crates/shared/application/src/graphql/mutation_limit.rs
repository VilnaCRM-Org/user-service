//! A document may ask for only so many mutations (OWASP API4:2023).
//!
//! Every root field of a mutation is one change, so aliases and fragments must not turn one
//! request into any number of them. A mutation that shares its response name is refused as well: the
//! library runs both fields, while the rate limiters take one token for each response name.
//!
//! A document of any kind is refused before the library reads it when it is too large
//! (`document_size`) or over what the rate limiters read.

use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::extensions::{Extension, ExtensionContext, ExtensionFactory, NextParseQuery};
use async_graphql::parser::parse_query;
use async_graphql::parser::types::{ExecutableDocument, OperationType, Selection, SelectionSet};
use async_graphql::{ServerError, ServerResult, Variables};
use async_trait::async_trait;
use axum::http::StatusCode;

use super::document_size::{fragment_set, is_too_large};
use super::error::problem_to_error;
use crate::http::Problem;
use crate::rate_limit::graphql::is_unreadable;

/// `extensions.code` of a document with too many mutations.
pub const TOO_MANY_MUTATIONS: &str = "TOO_MANY_MUTATIONS";

/// `extensions.code` of a document whose mutations use one response name twice.
pub const REPEATED_MUTATION: &str = "REPEATED_MUTATION";

/// `extensions.code` of a document that is too large, its fragments and variables written out,
/// nested too deeply, or has a name that is too long or a block string that does not end.
pub const DOCUMENT_TOO_LARGE: &str = "DOCUMENT_TOO_LARGE";

/// Extension factory: a document whose mutations select more than `max` root fields is refused
/// before any resolver runs.
#[derive(Debug, Clone, Copy)]
pub struct MutationLimit {
    max: usize,
}

impl MutationLimit {
    /// A limit of `max` root mutation fields per document.
    #[must_use]
    pub const fn new(max: usize) -> Self {
        Self { max }
    }
}

impl ExtensionFactory for MutationLimit {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(*self)
    }
}

#[async_trait]
impl Extension for MutationLimit {
    async fn parse_query(
        &self,
        context: &ExtensionContext<'_>,
        query: &str,
        variables: &Variables,
        next: NextParseQuery<'_>,
    ) -> ServerResult<ExecutableDocument> {
        if is_unreadable(query)
            || parse_query(query).is_ok_and(|document| {
                let given = variables.iter().map(|(name, value)| (name.as_str(), value));
                is_too_large(&document, given)
            })
        {
            return Err(refusal(Excess::Size, self.max));
        }
        let document = next.run(context, query, variables).await?;
        if let Some(excess) = exceeds(&document, self.max) {
            return Err(refusal(excess, self.max));
        }
        Ok(document)
    }
}

/// What a refused document has too much of.
#[derive(Debug, Clone, Copy)]
enum Excess {
    Mutations,
    /// More parts, values or levels, or longer names, than a document may have.
    Size,
    /// Two mutations of one operation with the same response name.
    Repeated,
}

/// Whether the mutations of `document` select more than `max` root fields: every alias and every
/// spread of a fragment counts, in every operation of the document, `__typename` does not. No
/// other field of an operation may have the response name of a mutation, `__typename` included.
/// The caller has bounded the selections of the document.
fn exceeds(document: &ExecutableDocument, max: usize) -> Option<Excess> {
    let mut sets: Vec<(usize, &SelectionSet)> = document
        .operations
        .iter()
        .filter(|(_name, operation)| operation.node.ty == OperationType::Mutation)
        .map(|(_name, operation)| &operation.node.selection_set.node)
        .enumerate()
        .collect();
    let mut names = HashMap::new();
    let (mut mutations, mut repeated) = (0_usize, false);
    while let Some((operation, set)) = sets.pop() {
        for item in &set.items {
            sets.extend(fragment_set(document, &item.node).map(|inner| (operation, inner)));
            let Selection::Field(field) = &item.node else {
                continue;
            };
            let mutates = field.node.name.node.as_str() != "__typename";
            mutations = mutations.saturating_add(usize::from(mutates));
            let name = (operation, field.node.response_key().node.as_str());
            let clash = names
                .insert(name, mutates)
                .is_some_and(|other| mutates || other);
            repeated |= clash;
        }
        if mutations > max {
            return Some(Excess::Mutations);
        }
    }
    repeated.then_some(Excess::Repeated)
}

fn refusal(excess: Excess, max: usize) -> ServerError {
    let detail = match excess {
        Excess::Mutations => format!("A request may hold at most {max} mutations."),
        Excess::Size => {
            "The request is too large, nested too deeply, or has a name that is too long or a block string that does not end.".to_owned()
        }
        Excess::Repeated => {
            "Each mutation of a request needs a response name of its own: give it an alias."
                .to_owned()
        }
    };
    let code = match excess {
        Excess::Mutations => TOO_MANY_MUTATIONS,
        Excess::Size => DOCUMENT_TOO_LARGE,
        Excess::Repeated => REPEATED_MUTATION,
    };
    let problem = Problem::blank(StatusCode::BAD_REQUEST)
        .with_detail(detail)
        .with_code(code);
    let mut error = problem_to_error(problem).into_server_error(async_graphql::Pos::default());
    error.locations.clear();
    error
}

#[cfg(test)]
mod tests;
