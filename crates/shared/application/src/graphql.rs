//! The GraphQL platform layer: errors in the shape of API Platform, the batch guard, the cursor
//! connection types and the final touch of every response (AD-18).

pub mod batch;
pub mod connection;
pub mod cursor;
mod document_size;
pub mod error;
pub mod finalize;
pub mod introspection;
pub mod iterable;
mod locale;
pub mod mutation_limit;

pub use connection::{CursorConnection, Edge, PageInfo, Resource};
pub use cursor::{PageArgs, Window};
pub(crate) use document_size::is_too_large;
pub use error::problem_to_error;
pub use finalize::{Finalize, MAX_COMPLEXITY, MAX_DEPTH};
pub use introspection::ForbidIntrospection;
pub use iterable::Iterable;
pub use locale::request_locale;
pub use mutation_limit::{
    DOCUMENT_TOO_LARGE, MutationLimit, REPEATED_MUTATION, TOO_MANY_MUTATIONS,
};
