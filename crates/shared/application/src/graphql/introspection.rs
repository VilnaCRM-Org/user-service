//! Introspection is refused where it is switched off.

use std::sync::Arc;

use async_graphql::extensions::{Extension, ExtensionContext, ExtensionFactory, NextParseQuery};
use async_graphql::parser::types::{ExecutableDocument, Selection, SelectionSet};
use async_graphql::{ServerError, ServerResult, Variables};
use async_trait::async_trait;

const MESSAGE: &str = "GraphQL introspection is not enabled.";

/// Extension factory: a query that selects `__schema` or `__type` anywhere is refused.
#[derive(Debug, Clone, Copy, Default)]
pub struct ForbidIntrospection;

impl ExtensionFactory for ForbidIntrospection {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Extension for ForbidIntrospection {
    async fn parse_query(
        &self,
        context: &ExtensionContext<'_>,
        query: &str,
        variables: &Variables,
        next: NextParseQuery<'_>,
    ) -> ServerResult<ExecutableDocument> {
        let document = next.run(context, query, variables).await?;
        if introspects(&document) {
            return Err(ServerError::new(MESSAGE, None));
        }
        Ok(document)
    }
}

fn introspects(document: &ExecutableDocument) -> bool {
    document
        .operations
        .iter()
        .any(|(_name, operation)| selects(&operation.node.selection_set.node))
        || document
            .fragments
            .values()
            .any(|fragment| selects(&fragment.node.selection_set.node))
}

fn selects(set: &SelectionSet) -> bool {
    set.items.iter().any(|item| match &item.node {
        Selection::Field(field) => {
            matches!(field.node.name.node.as_str(), "__schema" | "__type")
                || selects(&field.node.selection_set.node)
        }
        Selection::InlineFragment(fragment) => selects(&fragment.node.selection_set.node),
        Selection::FragmentSpread(_) => false,
    })
}

#[cfg(test)]
mod tests;
