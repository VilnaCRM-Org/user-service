//! The client registry in the table `oauth2_clients`.
//!
//! Removing a client deletes that row only: its tokens and codes stay until they expire.

use async_trait::async_trait;
use oauth_domain::client::{Client, ClientId};
use oauth_domain::repository::{ClientFilter, ClientRepository, OAuthStoreError};
use oauth_domain::secret::ClientSecretHash;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};

use super::{json, store_failed, stored_invalid};

/// The columns of a client, the lists as text.
macro_rules! columns {
    () => {
        "identifier, name, secret, redirect_uris::text AS redirect_uris, \
         grants::text AS grants, scopes::text AS scopes, active, allow_plain_text_pkce"
    };
}

/// The clients over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgClientRepository {
    pool: PgPool,
}

/// A row as it was read, before the model checks it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    identifier: String,
    name: String,
    secret: Option<String>,
    redirect_uris: Option<String>,
    grants: Option<String>,
    scopes: Option<String>,
    active: bool,
    allow_plain_text_pkce: bool,
}

impl Stored {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            identifier: row.try_get("identifier")?,
            name: row.try_get("name")?,
            secret: row.try_get("secret")?,
            redirect_uris: row.try_get("redirect_uris")?,
            grants: row.try_get("grants")?,
            scopes: row.try_get("scopes")?,
            active: row.try_get("active")?,
            allow_plain_text_pkce: row.try_get("allow_plain_text_pkce")?,
        })
    }

    fn check(self) -> Result<Client, sqlx::Error> {
        let secret = self
            .secret
            .as_deref()
            .map(ClientSecretHash::parse)
            .transpose()
            .map_err(stored_invalid)?;
        let client = Client::new(
            ClientId::parse(&self.identifier).map_err(stored_invalid)?,
            self.name,
            secret,
        )
        .with_redirect_uris(json::decode_redirect_uris(self.redirect_uris.as_deref())?)
        .with_grants(json::decode_grants(self.grants.as_deref())?)
        .with_scopes(json::decode_scopes(self.scopes.as_deref())?);
        Ok(Client {
            active: self.active,
            allow_plain_text_pkce: self.allow_plain_text_pkce,
            ..client
        })
    }
}

/// A filter list as the text of a JSON array, or `None` when the list is no criterion.
fn criterion(list: String, is_empty: bool) -> Option<String> {
    (!is_empty).then_some(list)
}

impl PgClientRepository {
    /// The repository over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Stores a client in one statement, unless its identifier belongs to a client with another name.
    ///
    /// Returns whether the client is stored. A known client keeps its `active` flag, so a client
    /// that was switched off stays off, also when that happens at the same moment.
    ///
    /// # Errors
    ///
    /// [`OAuthStoreError`] when the database fails.
    pub async fn register(&self, client: &Client) -> Result<bool, OAuthStoreError> {
        self.upsert_same_name(client)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn upsert_same_name(&self, client: &Client) -> Result<bool, sqlx::Error> {
        let stored = sqlx::query(
            "INSERT INTO oauth2_clients (identifier, name, secret, redirect_uris, grants, scopes, \
             active, allow_plain_text_pkce) VALUES ($1, $2, $3, $4::jsonb, $5::jsonb, $6::jsonb, $7, $8) \
             ON CONFLICT (identifier) DO UPDATE SET secret = EXCLUDED.secret, \
             redirect_uris = EXCLUDED.redirect_uris, grants = EXCLUDED.grants, \
             scopes = EXCLUDED.scopes, allow_plain_text_pkce = EXCLUDED.allow_plain_text_pkce \
             WHERE oauth2_clients.name = EXCLUDED.name",
        )
        .bind(client.id.as_str())
        .bind(&client.name)
        .bind(client.secret.as_ref().map(ClientSecretHash::as_str))
        .bind(json::encode_redirect_uris(&client.redirect_uris))
        .bind(json::encode_grants(&client.grants))
        .bind(json::encode_scopes(&client.scopes))
        .bind(client.active)
        .bind(client.allow_plain_text_pkce)
        .execute(&self.pool)
        .await?;
        Ok(stored.rows_affected() == 1)
    }

    async fn lookup(&self, id: &ClientId) -> Result<Option<Client>, sqlx::Error> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM oauth2_clients WHERE identifier = $1"
        ))
        .bind(id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        let stored = row.as_ref().map(Stored::from_row).transpose()?;
        stored.map(Stored::check).transpose()
    }

    async fn store(&self, client: &Client) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO oauth2_clients (identifier, name, secret, redirect_uris, grants, scopes, \
             active, allow_plain_text_pkce) VALUES ($1, $2, $3, $4::jsonb, $5::jsonb, $6::jsonb, $7, $8) \
             ON CONFLICT (identifier) DO UPDATE SET name = EXCLUDED.name, secret = EXCLUDED.secret, \
             redirect_uris = EXCLUDED.redirect_uris, grants = EXCLUDED.grants, \
             scopes = EXCLUDED.scopes, active = EXCLUDED.active, \
             allow_plain_text_pkce = EXCLUDED.allow_plain_text_pkce",
        )
        .bind(client.id.as_str())
        .bind(&client.name)
        .bind(client.secret.as_ref().map(ClientSecretHash::as_str))
        .bind(json::encode_redirect_uris(&client.redirect_uris))
        .bind(json::encode_grants(&client.grants))
        .bind(json::encode_scopes(&client.scopes))
        .bind(client.active)
        .bind(client.allow_plain_text_pkce)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn delete(&self, id: &ClientId) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM oauth2_clients WHERE identifier = $1")
            .bind(id.as_str())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn matching(&self, filter: &ClientFilter) -> Result<Vec<Client>, sqlx::Error> {
        let grants = criterion(
            json::encode_grants(&filter.grants),
            filter.grants.is_empty(),
        );
        let uris = criterion(
            json::encode_redirect_uris(&filter.redirect_uris),
            filter.redirect_uris.is_empty(),
        );
        let scopes = criterion(
            json::encode_scopes(&filter.scopes),
            filter.scopes.is_empty(),
        );
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM oauth2_clients \
             WHERE ($1::text IS NULL OR grants @> $1::jsonb) \
             AND ($2::text IS NULL OR redirect_uris @> $2::jsonb) \
             AND ($3::text IS NULL OR scopes @> $3::jsonb) \
             ORDER BY identifier"
        ))
        .bind(grants)
        .bind(uris)
        .bind(scopes)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|row| Stored::from_row(row)?.check())
        .collect()
    }
}

#[async_trait]
impl ClientRepository for PgClientRepository {
    async fn find(&self, id: &ClientId) -> Result<Option<Client>, OAuthStoreError> {
        self.lookup(id).await.map_err(|error| store_failed(&error))
    }

    async fn save(&self, client: &Client) -> Result<(), OAuthStoreError> {
        self.store(client)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn remove(&self, id: &ClientId) -> Result<(), OAuthStoreError> {
        self.delete(id).await.map_err(|error| store_failed(&error))
    }

    async fn list(&self, filter: &ClientFilter) -> Result<Vec<Client>, OAuthStoreError> {
        self.matching(filter)
            .await
            .map_err(|error| store_failed(&error))
    }
}

#[cfg(test)]
mod tests;
