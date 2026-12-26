//! The dependencies whose health the service reports.

/// A dependency that the service probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dependency {
    /// The PostgreSQL database.
    Database,
    /// The Valkey that holds the cache and the counters.
    Cache,
    /// The message broker. The web process does not probe it (ADR 0006).
    MessageBroker,
    /// The mounted key files of the access tokens.
    KeyMaterial,
}

impl Dependency {
    /// The wire identifier of the dependency.
    #[must_use]
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Cache => "cache",
            Self::MessageBroker => "message_broker",
            Self::KeyMaterial => "key_material",
        }
    }

    /// The message that reports the dependency as failing; identical in every environment.
    #[must_use]
    pub const fn failure_message(self) -> &'static str {
        match self {
            Self::Database => "Database is not available",
            Self::Cache => "Cache is not working",
            Self::MessageBroker => "Message broker is not available",
            Self::KeyMaterial => "Key material is not readable",
        }
    }
}

#[cfg(test)]
mod tests;
