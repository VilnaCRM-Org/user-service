//! Identifier generator port.

use crate::value_object::uuid::Uuid;

/// Source of new identifiers.
///
/// Production code creates identifiers only through this port, so a test gets predictable ones.
pub trait UuidGenerator: std::fmt::Debug + Send + Sync {
    /// A new identifier.
    fn generate(&self) -> Uuid;
}
