//! The store of a batch of registrations: every account, token, event and mail of the batch in one
//! transaction, so that a failure at any of them leaves nothing behind.
//!
//! The batch is written with four statements, one for the accounts, one for the tokens, one for the
//! events and one for the mails, each reading its rows from arrays in the order of the batch. The
//! rows and the rules are those of the registration of one account (`PgRegistrationStore::write`).

use std::collections::{HashMap, HashSet};

use shared_infrastructure::persistence::UnitOfWork;
use shared_infrastructure::persistence::outbox;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use user_domain::confirmation::{MailedWriteError, Registration};
use user_domain::user::{AvatarKey, SavedUser, UserRepositoryError};

use super::confirmation_tokens::{PgRegistrationStore, insert_consent, unavailable};
use super::users::NORMALIZED_EMAIL_INDEX;

/// The accounts of the batch: the upsert of one account (`users.rs`) read from arrays. It returns
/// the address that each row had before, for the cache.
const UPSERT_ALL: &str = "WITH previous AS (SELECT id, email FROM users WHERE id = ANY($1::uuid[])), \
    written AS (INSERT INTO users (id, email, normalized_email, initials, password, confirmed, \
    two_factor_enabled, two_factor_secret, last_accepted_totp_timestep, has_password, \
    pending_email, avatar_key) \
    SELECT id, email, normalized_email, initials, password, confirmed, two_factor_enabled, \
    two_factor_secret, last_accepted_totp_timestep, has_password, pending_email, avatar_key \
    FROM unnest($1::uuid[], $2::text[], $3::text[], $4::text[], $5::text[], $6::bool[], \
    $7::bool[], $8::text[], $9::bigint[], $10::bool[], $11::text[], $12::text[]) \
    WITH ORDINALITY AS batch(id, email, normalized_email, initials, password, confirmed, \
    two_factor_enabled, two_factor_secret, last_accepted_totp_timestep, has_password, \
    pending_email, avatar_key, ordinal) \
    ORDER BY ordinal \
    ON CONFLICT (id) DO UPDATE SET email = EXCLUDED.email, \
    normalized_email = EXCLUDED.normalized_email, initials = EXCLUDED.initials, \
    password = EXCLUDED.password, confirmed = EXCLUDED.confirmed, \
    two_factor_enabled = EXCLUDED.two_factor_enabled, \
    two_factor_secret = EXCLUDED.two_factor_secret, \
    last_accepted_totp_timestep = CASE \
    WHEN users.two_factor_secret IS NOT DISTINCT FROM EXCLUDED.two_factor_secret \
    THEN GREATEST(users.last_accepted_totp_timestep, EXCLUDED.last_accepted_totp_timestep) \
    ELSE EXCLUDED.last_accepted_totp_timestep END, \
    has_password = EXCLUDED.has_password, pending_email = EXCLUDED.pending_email, \
    avatar_key = EXCLUDED.avatar_key \
    RETURNING id) \
    SELECT written.id AS id, previous.email AS previous_email \
    FROM written LEFT JOIN previous ON previous.id = written.id";

/// The tokens of the batch.
const INSERT_TOKENS: &str = "INSERT INTO confirmation_tokens (token_hash, user_id, email, times_sent, \
    allowed_to_send_after, expires_at) \
    SELECT token_hash, user_id, email, times_sent, allowed_to_send_after, expires_at \
    FROM unnest($1::text[], $2::text[], $3::text[], $4::int[], $5::timestamptz[], $6::timestamptz[]) \
    WITH ORDINALITY AS batch(token_hash, user_id, email, times_sent, allowed_to_send_after, \
    expires_at, ordinal) ORDER BY ordinal";

/// Writes every registration in order in one transaction and forgets the cache keys of the
/// accounts once it is committed.
///
/// # Errors
///
/// [`MailedWriteError::Store`] when an address is owned by another account or the database fails,
/// [`MailedWriteError::Limit`] when the day has too few sign-up mails left; nothing is stored then.
pub(super) async fn store_all(
    store: &PgRegistrationStore,
    registrations: &[Registration],
) -> Result<(), MailedWriteError> {
    if registrations.is_empty() {
        return Ok(());
    }
    let mut work = UnitOfWork::begin(store.pool()).await.map_err(unavailable)?;
    let saved = match write_all(store, work.connection(), registrations).await {
        Ok(saved) => saved,
        Err(error) if is_duplicate_email(&error) => {
            // The transaction is rolled back when `work` is dropped.
            drop(work);
            let entries: Vec<_> = registrations.iter().map(Entry::of).collect();
            return Err(duplicate(store.pool(), &entries).await.into());
        }
        Err(error) => return Err(unavailable(error).into()),
    };
    store.take_quota(work.connection(), registrations).await?;
    work.commit().await.map_err(unavailable)?;
    for (registration, saved) in registrations.iter().zip(&saved) {
        store.forget(&registration.user, saved).await;
    }
    Ok(())
}

/// The failure of a statement of the batch: the database, or a payload that cannot be sealed.
#[derive(Debug, thiserror::Error)]
enum BatchError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Mail(#[from] shared_infrastructure::mail::AppendError),
}

fn is_duplicate_email(error: &BatchError) -> bool {
    matches!(error, BatchError::Database(error) if error
        .as_database_error()
        .and_then(|database| database.constraint())
        == Some(NORMALIZED_EMAIL_INDEX))
}

async fn write_all(
    store: &PgRegistrationStore,
    connection: &mut PgConnection,
    registrations: &[Registration],
) -> Result<Vec<SavedUser>, BatchError> {
    let saved = upsert_users(connection, registrations).await?;
    for registration in registrations {
        insert_consent(
            connection,
            &registration.user,
            registration.consent.as_ref(),
        )
        .await?;
    }
    insert_tokens(connection, registrations).await?;
    let events: Vec<_> = registrations
        .iter()
        .flat_map(|registration| registration.outbox.iter().cloned())
        .collect();
    outbox::append(connection, &events).await?;
    let ids: Vec<String> = registrations
        .iter()
        .map(|registration| registration.user.id().to_string())
        .collect();
    let records: Vec<_> = ids
        .iter()
        .zip(registrations)
        .map(|(id, registration)| (id.as_str(), registration.mails.as_slice()))
        .collect();
    store
        .mail()
        .append_for_records(connection, &records, store.now())
        .await?;
    Ok(saved)
}

/// The columns of the accounts of a batch, one array per column, in the order of the batch.
#[derive(Default)]
struct UserColumns<'a> {
    ids: Vec<uuid::Uuid>,
    emails: Vec<&'a str>,
    normalized: Vec<&'a str>,
    initials: Vec<&'a str>,
    passwords: Vec<&'a str>,
    confirmed: Vec<bool>,
    two_factor_enabled: Vec<bool>,
    two_factor_secrets: Vec<Option<&'a str>>,
    timesteps: Vec<Option<i64>>,
    has_password: Vec<Option<bool>>,
    pending_emails: Vec<Option<&'a str>>,
    avatar_keys: Vec<Option<&'a str>>,
}

impl<'a> UserColumns<'a> {
    fn of(registrations: &'a [Registration]) -> Self {
        let mut columns = Self::default();
        for registration in registrations {
            let record = registration.user.record();
            columns.ids.push(record.id.as_uuid());
            columns.emails.push(&record.email);
            columns
                .normalized
                .push(registration.user.normalized_email());
            columns.initials.push(&record.initials);
            columns.passwords.push(&record.password_hash);
            columns.confirmed.push(record.confirmed);
            columns.two_factor_enabled.push(record.two_factor_enabled);
            columns
                .two_factor_secrets
                .push(record.two_factor_secret.as_deref());
            columns.timesteps.push(record.last_accepted_totp_timestep);
            columns.has_password.push(record.has_password);
            columns.pending_emails.push(record.pending_email.as_deref());
            columns
                .avatar_keys
                .push(record.avatar_key.as_ref().map(AvatarKey::as_str));
        }
        columns
    }
}

/// Upserts the accounts and returns, in the order of the batch, what each row replaced.
async fn upsert_users(
    connection: &mut PgConnection,
    registrations: &[Registration],
) -> Result<Vec<SavedUser>, sqlx::Error> {
    let columns = UserColumns::of(registrations);
    let previous: HashMap<uuid::Uuid, Option<String>> =
        sqlx::query_as::<_, (uuid::Uuid, Option<String>)>(UPSERT_ALL)
            .bind(&columns.ids)
            .bind(&columns.emails)
            .bind(&columns.normalized)
            .bind(&columns.initials)
            .bind(&columns.passwords)
            .bind(&columns.confirmed)
            .bind(&columns.two_factor_enabled)
            .bind(&columns.two_factor_secrets)
            .bind(&columns.timesteps)
            .bind(&columns.has_password)
            .bind(&columns.pending_emails)
            .bind(&columns.avatar_keys)
            .fetch_all(&mut *connection)
            .await?
            .into_iter()
            .collect();
    Ok(columns
        .ids
        .iter()
        .map(|id| SavedUser {
            previous_email: previous.get(id).cloned().flatten(),
        })
        .collect())
}

async fn insert_tokens(
    connection: &mut PgConnection,
    registrations: &[Registration],
) -> Result<(), sqlx::Error> {
    let tokens: Vec<_> = registrations
        .iter()
        .map(|registration| &registration.token)
        .collect();
    sqlx::query(INSERT_TOKENS)
        .bind(
            tokens
                .iter()
                .map(|token| token.token_hash.as_str())
                .collect::<Vec<_>>(),
        )
        .bind(
            tokens
                .iter()
                .map(|token| token.user_id.to_string())
                .collect::<Vec<_>>(),
        )
        .bind(
            tokens
                .iter()
                .map(|token| token.email.as_str())
                .collect::<Vec<_>>(),
        )
        .bind(
            tokens
                .iter()
                .map(|token| i32::try_from(token.times_sent).unwrap_or(i32::MAX))
                .collect::<Vec<_>>(),
        )
        .bind(
            tokens
                .iter()
                .map(|token| OffsetDateTime::from(token.allowed_to_send_after))
                .collect::<Vec<_>>(),
        )
        .bind(
            tokens
                .iter()
                .map(|token| OffsetDateTime::from(token.expires_at))
                .collect::<Vec<_>>(),
        )
        .execute(connection)
        .await
        .map(|_inserted| ())
}

/// What the refusal of a batch needs of a registration: its id and its two forms of the address.
struct Entry<'a> {
    id: uuid::Uuid,
    normalized: &'a str,
    email: &'a str,
}

impl<'a> Entry<'a> {
    fn of(registration: &'a Registration) -> Self {
        Self {
            id: registration.user.id().as_uuid(),
            normalized: registration.user.normalized_email(),
            email: &registration.user.record().email,
        }
    }
}

/// The error of a batch that met an address that another account owns: the address of the first
/// registration, in the order of the batch, that the row-by-row write would have refused.
async fn duplicate(pool: &PgPool, entries: &[Entry<'_>]) -> UserRepositoryError {
    let normalized: Vec<&str> = entries.iter().map(|entry| entry.normalized).collect();
    let ids: Vec<uuid::Uuid> = entries.iter().map(|entry| entry.id).collect();
    let owned: Result<Vec<String>, sqlx::Error> = sqlx::query_scalar(
        "SELECT normalized_email FROM users WHERE normalized_email = ANY($1::text[]) \
         AND id <> ALL($2::uuid[])",
    )
    .bind(&normalized)
    .bind(&ids)
    .fetch_all(pool)
    .await;
    refusal(entries, owned)
}

/// The error that the lookup of the owned addresses (`owned`) gives the batch: the first refused
/// address, or `Unavailable` when the lookup failed or found none.
fn refusal(entries: &[Entry<'_>], owned: Result<Vec<String>, sqlx::Error>) -> UserRepositoryError {
    match owned {
        Ok(owned) => {
            let owned: HashSet<&str> = owned.iter().map(String::as_str).collect();
            first_refused(entries, &owned).map_or(UserRepositoryError::Unavailable, |email| {
                UserRepositoryError::DuplicateEmail {
                    email: email.to_owned(),
                }
            })
        }
        Err(error) => unavailable(error),
    }
}

/// The address of the first entry whose normalised address another account owns (`owned`) or an
/// earlier entry of the batch already holds. An address is never empty: the registration of a user
/// refuses it, so the unique index (which skips empty addresses) covers every address here.
fn first_refused<'a>(entries: &[Entry<'a>], owned: &HashSet<&str>) -> Option<&'a str> {
    let mut seen = HashSet::new();
    entries.iter().find_map(|entry| {
        let refused = owned.contains(entry.normalized) || !seen.insert(entry.normalized);
        refused.then_some(entry.email)
    })
}

#[cfg(test)]
mod tests;
