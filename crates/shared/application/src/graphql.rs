//! The GraphQL platform layer: errors in the shape of API Platform, the batch guard, the cursor
//! connection types and the final touch of every response (AD-18).

pub mod batch;
pub mod connection;
pub mod cursor;
pub mod error;
pub mod finalize;
pub mod introspection;
pub mod iterable;
pub mod mutation_limit;

pub use connection::{CursorConnection, Edge, PageInfo, Resource};
pub use cursor::{PageArgs, Window};
pub use error::problem_to_error;
pub use finalize::{Finalize, MAX_COMPLEXITY, MAX_DEPTH};
pub use introspection::ForbidIntrospection;
pub use iterable::Iterable;
pub use mutation_limit::{
    MutationLimit, REPEATED_MUTATION, TOO_MANY_MUTATIONS, TOO_MANY_SELECTIONS,
};
