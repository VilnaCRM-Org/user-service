//! A document may ask for only so many mutations (OWASP API4:2023).
//!
//! Every root field of a mutation is one change, so aliases and fragments must not turn one
//! request into any number of them. Two root fields of one response name are refused as well: the
//! library runs both of them, while the rate limiters take one token for each response name.
//!
//! A document of any kind may also hold only so many selections with its fragments written out: the
//! library follows every spread before its own limits apply.

use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::extensions::{Extension, ExtensionContext, ExtensionFactory, NextParseQuery};
use async_graphql::parser::parse_query;
use async_graphql::parser::types::{ExecutableDocument, OperationType, Selection, SelectionSet};
use async_graphql::{ServerError, ServerResult, Variables};
use async_trait::async_trait;
use axum::http::StatusCode;

use super::error::problem_to_error;
use crate::http::Problem;

/// `extensions.code` of a document with too many mutations.
pub const TOO_MANY_MUTATIONS: &str = "TOO_MANY_MUTATIONS";

/// `extensions.code` of a document whose mutations use one response name twice.
pub const REPEATED_MUTATION: &str = "REPEATED_MUTATION";

/// `extensions.code` of a document that holds too many selections.
pub const TOO_MANY_SELECTIONS: &str = "TOO_MANY_SELECTIONS";

/// How many selections are followed at most; a document that needs more is refused before the
/// library reads it, so that fragments that spread each other cost no more than this.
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
        if parse_query(query).is_ok_and(|document| is_too_large(&document)) {
            return Err(refusal(Excess::Selections, self.max));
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
    /// More selections than the walk follows, whatever they select.
    Selections,
    /// Two mutations of one operation with the same response name.
    Repeated,
}

/// Whether the operations and the fragments of `document` hold more selections than the walk
/// follows, each spread counted as if the fragment stood in its place.
fn is_too_large(document: &ExecutableDocument) -> bool {
    let mut sets: Vec<&SelectionSet> = document
        .operations
        .iter()
        .map(|(_name, operation)| &operation.node.selection_set.node)
        .chain(
            document
                .fragments
                .values()
                .map(|fragment| &fragment.node.selection_set.node),
        )
        .collect();
    let mut selections = 0_usize;
    while let Some(set) = sets.pop() {
        for item in &set.items {
            selections = selections.saturating_add(1);
            if selections > MAX_SELECTIONS {
                return true;
            }
            if let Selection::Field(field) = &item.node {
                sets.push(&field.node.selection_set.node);
            }
            sets.extend(nested(document, &item.node));
        }
    }
    false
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
            sets.extend(nested(document, &item.node).map(|inner| (operation, inner)));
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

/// The selections that a fragment puts in the place of `selection`.
fn nested<'d>(
    document: &'d ExecutableDocument,
    selection: &'d Selection,
) -> Option<&'d SelectionSet> {
    match selection {
        Selection::Field(_) => None,
        Selection::InlineFragment(fragment) => Some(&fragment.node.selection_set.node),
        Selection::FragmentSpread(spread) => document
            .fragments
            .get(&spread.node.fragment_name.node)
            .map(|fragment| &fragment.node.selection_set.node),
    }
}

fn refusal(excess: Excess, max: usize) -> ServerError {
    let detail = match excess {
        Excess::Mutations => format!("A request may hold at most {max} mutations."),
        Excess::Selections => "The request holds too many selections.".to_owned(),
        Excess::Repeated => {
            "Each mutation of a request needs a response name of its own: give it an alias."
                .to_owned()
        }
    };
    let code = match excess {
        Excess::Mutations => TOO_MANY_MUTATIONS,
        Excess::Selections => TOO_MANY_SELECTIONS,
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
