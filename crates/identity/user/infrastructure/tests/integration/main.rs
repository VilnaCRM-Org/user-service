//! Integration tests of the user adapters that need the test stack: PostgreSQL (one database per
//! test, migrated from the `migrations/` directory) and Valkey.

#[cfg(test)]
mod cache;
#[cfg(test)]
mod support;
#[cfg(test)]
mod users;
