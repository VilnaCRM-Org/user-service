//! A document may ask for only so many mutations (OWASP API4:2023).
//!
//! Every root field of a mutation is one change, so aliases and fragments must not turn one
//! request into any number of them.

use std::sync::Arc;

use async_graphql::extensions::{Extension, ExtensionContext, ExtensionFactory, NextParseQuery};
use async_graphql::parser::types::{ExecutableDocument, OperationType, Selection};
use async_graphql::{ServerError, ServerResult, Variables};
use async_trait::async_trait;
use axum::http::StatusCode;

use super::error::problem_to_error;
use crate::http::Problem;

/// `extensions.code` of a document with too many mutations.
pub const TOO_MANY_MUTATIONS: &str = "TOO_MANY_MUTATIONS";

/// How many selections are followed at most; a document that needs more is refused, so that
/// fragments that spread each other cost no more than this.
const MAX_SELECTIONS: usize = 10_000;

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
    /// More selections than the count walks, however many of them are mutations.
    Selections,
}

/// Whether the mutations of `document` select more than `max` root fields: every alias and every
/// spread of a fragment counts, in every operation of the document, `__typename` does not.
fn exceeds(document: &ExecutableDocument, max: usize) -> Option<Excess> {
    let mut sets: Vec<_> = document
        .operations
        .iter()
        .filter(|(_name, operation)| operation.node.ty == OperationType::Mutation)
        .map(|(_name, operation)| &operation.node.selection_set.node)
        .collect();
    let (mut fields, mut selections) = (0_usize, 0_usize);
    while let Some(set) = sets.pop() {
        for item in &set.items {
            selections = selections.saturating_add(1);
            match &item.node {
                Selection::Field(field) if field.node.name.node.as_str() != "__typename" => {
                    fields = fields.saturating_add(1);
                }
                Selection::Field(_) => {}
                Selection::InlineFragment(fragment) => {
                    sets.push(&fragment.node.selection_set.node);
                }
                Selection::FragmentSpread(spread) => {
                    if let Some(fragment) = document.fragments.get(&spread.node.fragment_name.node)
                    {
                        sets.push(&fragment.node.selection_set.node);
                    }
                }
            }
            if fields > max {
                return Some(Excess::Mutations);
            }
            if selections > MAX_SELECTIONS {
                return Some(Excess::Selections);
            }
        }
    }
    None
}

fn refusal(excess: Excess, max: usize) -> ServerError {
    let detail = match excess {
        Excess::Mutations => format!("A request may hold at most {max} mutations."),
        Excess::Selections => "The mutations of the request hold too many selections.".to_owned(),
    };
    let problem = Problem::blank(StatusCode::BAD_REQUEST)
        .with_detail(detail)
        .with_code(TOO_MANY_MUTATIONS);
    let mut error = problem_to_error(problem).into_server_error(async_graphql::Pos::default());
    error.locations.clear();
    error
}

#[cfg(test)]
mod tests;
