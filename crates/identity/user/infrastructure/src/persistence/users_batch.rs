//! The store of a batch of registrations: every account, token, event and mail of the batch in one
//! transaction, so that a failure at any of them leaves nothing behind.

use shared_infrastructure::persistence::UnitOfWork;
use user_domain::confirmation::Registration;
use user_domain::user::UserRepositoryError;

use super::confirmation_tokens::{PgRegistrationStore, unavailable};

/// Writes every registration in order in one transaction and forgets the cache keys of the
/// accounts once it is committed.
///
/// # Errors
///
/// [`UserRepositoryError::DuplicateEmail`] when an address is owned by another account,
/// [`UserRepositoryError::Unavailable`] when the database fails; nothing is stored then.
pub(super) async fn store_all(
    store: &PgRegistrationStore,
    registrations: &[Registration],
) -> Result<(), UserRepositoryError> {
    let mut work = UnitOfWork::begin(store.pool()).await.map_err(unavailable)?;
    let mut saved = Vec::with_capacity(registrations.len());
    for registration in registrations {
        saved.push(store.write(work.connection(), registration).await?);
    }
    work.commit().await.map_err(unavailable)?;
    for (registration, saved) in registrations.iter().zip(&saved) {
        store.forget(&registration.user, saved).await;
    }
    Ok(())
}
