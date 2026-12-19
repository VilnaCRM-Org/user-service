//! The merged GraphQL schema: one root per operation type, one merged object per feature area.
#![expect(
    clippy::useless_let_if_seq,
    reason = "the MergedObject derive expands to code that triggers this lint"
)]

use crate::graphql::artefacts::{
    AuthPayloadQuery, EmptyResponseMutation, EmptyResponseQuery, HealthCheckMutation,
    HealthCheckQuery, Iterable, NodeQuery,
};
use crate::graphql::slots::{MutationSlots, QuerySlots};
use async_graphql::{EmptySubscription, MergedObject, SDLExportOptions, Schema, SchemaBuilder};
use shared_application::graphql::{Finalize, ForbidIntrospection};

/// Deepest query accepted.
pub const MAX_DEPTH: usize = shared_application::graphql::MAX_DEPTH;
/// Most complex query accepted.
pub const MAX_COMPLEXITY: usize = shared_application::graphql::MAX_COMPLEXITY;

/// Query root.
#[derive(Debug, MergedObject, Default)]
pub struct Query(
    QuerySlots,
    NodeQuery,
    AuthPayloadQuery,
    EmptyResponseQuery,
    HealthCheckQuery,
);

/// Mutation root.
#[derive(Debug, MergedObject, Default)]
pub struct Mutation(MutationSlots, EmptyResponseMutation, HealthCheckMutation);

/// The schema type of the service: no subscription.
pub type ApiSchema = Schema<Query, Mutation, EmptySubscription>;

/// A builder for the schema with introspection on; the caller adds the state of every context
/// with `.data(..)`.
#[must_use]
pub fn builder() -> SchemaBuilder<Query, Mutation, EmptySubscription> {
    builder_for(true)
}

/// A builder for the schema with the limits of the service.
///
/// A query may be 20 levels deep and cost 500; the responses get their final touch; introspection
/// is on only when `introspection` is set (it is not in `prod`).
#[must_use]
pub fn builder_for(introspection: bool) -> SchemaBuilder<Query, Mutation, EmptySubscription> {
    let builder = Schema::build(Query::default(), Mutation::default(), EmptySubscription)
        .limit_depth(MAX_DEPTH)
        .limit_complexity(MAX_COMPLEXITY)
        .register_output_type::<Iterable>()
        .extension(Finalize);
    if introspection {
        builder
    } else {
        builder
            .disable_introspection()
            .extension(ForbidIntrospection)
    }
}

/// The root types, in the order that the SDL lists them first, as the PHP snapshot does.
const ROOT_TYPES: [&str; 2] = ["type Query {", "type Mutation {"];

/// Moves the definitions of the root types to the head of `sdl`, `Query` first, and keeps the
/// order of every other definition. A definition is a block between blank lines; the description
/// of a root type travels with it.
fn roots_first(sdl: &str) -> String {
    let blocks: Vec<&str> = sdl.split("\n\n").collect();
    let is_root = |block: &str, root: &str| block.lines().any(|line| line == root);
    let mut ordered: Vec<&str> = Vec::with_capacity(blocks.len());
    for root in ROOT_TYPES {
        ordered.extend(blocks.iter().copied().filter(|block| is_root(block, root)));
    }
    ordered.extend(
        blocks
            .iter()
            .copied()
            .filter(|block| !ROOT_TYPES.iter().any(|root| is_root(block, root))),
    );
    ordered.join("\n\n")
}

/// The schema definition language of the schema, sorted so that it is byte-stable (AD-17), with
/// the root types first.
#[must_use]
pub fn sdl() -> String {
    roots_first(
        &builder().finish().sdl_with_options(
            SDLExportOptions::new()
                .sorted_fields()
                .sorted_arguments()
                .sorted_enum_items()
                .prefer_single_line_descriptions()
                .use_space_ident()
                .indent_width(2),
        ),
    )
}

#[cfg(test)]
mod tests;
