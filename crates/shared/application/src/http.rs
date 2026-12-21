//! HTTP adapters shared by every bounded context: the problem document, the problem-aware
//! extractors, the fallbacks and the request-budget middleware.

pub mod client;
pub mod extract;
pub mod fallback;
pub mod guards;
pub mod limits;
pub mod middleware;
pub mod nul;
pub mod problem;
pub mod query_rules;
pub mod render;

pub use client::{ClientAddress, ClientDetails};
pub use extract::{ApiJson, ApiPath, ValidatedJson, ValidatedQuery};
pub use problem::{
    DependencyFailure, PROBLEM_CONTENT_TYPE, Problem, TITLE_ERROR, TYPE_BLANK,
    TYPE_DEPENDENCY_UNAVAILABLE, Translation, ValidationProblem, Violation, violation_lines,
};
