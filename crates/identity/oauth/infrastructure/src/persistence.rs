//! The four OAuth tables over PostgreSQL, one file per table.
//!
//! Every adapter of this module is safe behind `PgBouncer` in transaction mode (`make pooler-safety`
//! checks the sources): no session state, no named prepared statement, no advisory lock. The queries
//! are checked at run time, so the crate compiles without a database.
//!
//! Lists (`redirect_uris`, `grants`, `scopes`) are `jsonb` columns that travel as text and are cast
//! in the statement. A stored grant, scope or redirect URI that the model no longer knows (the PHP
//! password grant, for one) is dropped when a row is read: the client can do less, never more.

pub mod access_token;
pub mod authorization_code;
pub mod client;
pub mod credentials_revoker;
mod json;
pub mod reaper;
pub mod refresh_token;
mod token_table;

use std::time::SystemTime;

use oauth_domain::repository::OAuthStoreError;
use time::OffsetDateTime;

/// Logs the failure of the database and returns the error of the port, which carries no detail.
pub(crate) fn store_failed(error: &sqlx::Error) -> OAuthStoreError {
    tracing::warn!(error = %error, "the OAuth store failed");
    OAuthStoreError
}

/// A stored value that the model does not accept, as a decoding error of sqlx.
pub(crate) fn stored_invalid(error: impl std::error::Error + Send + Sync + 'static) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(error))
}

/// The instant as the database column holds it.
pub(crate) fn column_time(instant: SystemTime) -> OffsetDateTime {
    OffsetDateTime::from(instant)
}

/// The instant a column holds.
pub(crate) fn instant(time: OffsetDateTime) -> SystemTime {
    SystemTime::from(time)
}

#[cfg(test)]
mod tests;
