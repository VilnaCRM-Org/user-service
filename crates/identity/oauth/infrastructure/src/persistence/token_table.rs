//! The statements that the access tokens and the authorization codes share: the two tables have the
//! same columns.

use std::time::SystemTime;

use oauth_domain::client::ClientId;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;

use super::{column_time, json, stored_invalid};

/// The statements of one of the two tables.
#[derive(Debug, Clone, Copy)]
pub(super) struct TokenTable {
    find: &'static str,
    save: &'static str,
    clear_expired: &'static str,
    revoke: &'static str,
}

/// The statements over the table `$table`.
macro_rules! token_table {
    ($table:literal) => {
        TokenTable {
            find: concat!(
                "SELECT identifier, expiry, user_identifier, revoked, scopes::text AS scopes, client \
                 FROM ",
                $table,
                " WHERE identifier = $1 AND expiry > $2"
            ),
            save: concat!(
                "INSERT INTO ",
                $table,
                " (identifier, expiry, user_identifier, revoked, scopes, client) \
                 VALUES ($1, $2, $3, $4, $5::jsonb, $6) \
                 ON CONFLICT (identifier) DO UPDATE SET expiry = EXCLUDED.expiry, \
                 user_identifier = EXCLUDED.user_identifier, revoked = EXCLUDED.revoked, \
                 scopes = EXCLUDED.scopes, client = EXCLUDED.client"
            ),
            clear_expired: concat!("DELETE FROM ", $table, " WHERE expiry < $1"),
            revoke: concat!(
                "UPDATE ",
                $table,
                " SET revoked = TRUE WHERE identifier = $1 AND expiry > $2 AND revoked = FALSE"
            ),
        }
    };
}

/// The table of the access tokens.
pub(super) const ACCESS_TOKENS: TokenTable = token_table!("oauth2_access_tokens");

/// The table of the authorization codes.
pub(super) const AUTHORIZATION_CODES: TokenTable = token_table!("oauth2_authorization_codes");

/// A token or a code to write.
#[derive(Debug, Clone, Copy)]
pub(super) struct Record<'a> {
    pub(super) id: &'a TokenId,
    pub(super) expiry: SystemTime,
    pub(super) user_identifier: Option<&'a str>,
    pub(super) revoked: bool,
    pub(super) scopes: &'a [Scope],
    pub(super) client: &'a ClientId,
}

/// A row as it was read, before the model checks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stored {
    pub(super) identifier: String,
    pub(super) expiry: OffsetDateTime,
    pub(super) user_identifier: Option<String>,
    pub(super) revoked: bool,
    pub(super) scopes: Option<String>,
    pub(super) client: String,
}

/// A row that the model accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Checked {
    pub(super) id: TokenId,
    pub(super) expiry: SystemTime,
    pub(super) user_identifier: Option<String>,
    pub(super) revoked: bool,
    pub(super) scopes: Vec<Scope>,
    pub(super) client: ClientId,
}

impl Stored {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            identifier: row.try_get("identifier")?,
            expiry: row.try_get("expiry")?,
            user_identifier: row.try_get("user_identifier")?,
            revoked: row.try_get("revoked")?,
            scopes: row.try_get("scopes")?,
            client: row.try_get("client")?,
        })
    }

    /// The row as the types of the model.
    pub(super) fn check(self) -> Result<Checked, sqlx::Error> {
        Ok(Checked {
            id: TokenId::parse(&self.identifier).map_err(stored_invalid)?,
            expiry: super::instant(self.expiry),
            user_identifier: self.user_identifier,
            revoked: self.revoked,
            scopes: json::decode_scopes(self.scopes.as_deref())?,
            client: ClientId::parse(&self.client).map_err(stored_invalid)?,
        })
    }
}

impl TokenTable {
    /// The row `id` while it expires after `now`.
    pub(super) async fn find(
        self,
        pool: &PgPool,
        id: &TokenId,
        now: SystemTime,
    ) -> Result<Option<Stored>, sqlx::Error> {
        sqlx::query(self.find)
            .bind(id.as_str())
            .bind(column_time(now))
            .fetch_optional(pool)
            .await?
            .as_ref()
            .map(Stored::from_row)
            .transpose()
    }

    /// Inserts the row or replaces the one with the same identifier.
    pub(super) async fn save(self, pool: &PgPool, record: Record<'_>) -> Result<(), sqlx::Error> {
        sqlx::query(self.save)
            .bind(record.id.as_str())
            .bind(column_time(record.expiry))
            .bind(record.user_identifier)
            .bind(record.revoked)
            .bind(json::encode_scopes(record.scopes))
            .bind(record.client.as_str())
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Revokes the row `id` if it expires after `now` and is not revoked yet, in one statement,
    /// and returns whether this call did.
    pub(super) async fn revoke(
        self,
        pool: &PgPool,
        id: &TokenId,
        now: SystemTime,
    ) -> Result<bool, sqlx::Error> {
        let updated = sqlx::query(self.revoke)
            .bind(id.as_str())
            .bind(column_time(now))
            .execute(pool)
            .await?;
        Ok(updated.rows_affected() == 1)
    }

    /// Deletes the rows that expired before `now` and returns how many.
    pub(super) async fn clear_expired(
        self,
        pool: &PgPool,
        now: SystemTime,
    ) -> Result<u64, sqlx::Error> {
        let cleared = sqlx::query(self.clear_expired)
            .bind(column_time(now))
            .execute(pool)
            .await?;
        Ok(cleared.rows_affected())
    }
}

#[cfg(test)]
mod tests;
