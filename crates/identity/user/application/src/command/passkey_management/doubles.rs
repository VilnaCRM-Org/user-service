//! Doubles of the ports of the passkey management, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record as user_record};
use user_domain::passkey::{
    GuardedSave, PasskeyCredential, PasskeyCredentialStore, PasskeyStoreError, PasskeyUsage,
};
use user_domain::user::UserRecord;

use super::{PasskeyManagementHandler, PasskeyManagementPorts};
use crate::command::passkey_registration::doubles::{MemoryCredentials, RecordedEvents};
use crate::command::passkey_sign_in::doubles::{record_of_credential, start};
use crate::command::sign_in::doubles::RecordedAudit;
use crate::command::social_sign_in::doubles::MemoryIdentities;
use crate::step_up::StepUp;
use crate::step_up::doubles::recent;

pub(crate) use crate::command::passkey_registration::doubles::{service, signed_in};
pub(crate) use crate::command::passkey_sign_in::doubles::USER_ID;

/// The address of the account of the tests.
pub(crate) const EMAIL: &str = "ann@example.com";
/// The identifier of another user.
pub(crate) const OTHER_USER: &str = "00000000-0000-0000-0000-000000000009";
/// The topic of the events.
pub(crate) const TOPIC: &str = "user.events.v1";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A passkey of `user_id` with the row id `id` and the credential id `credential_id`.
pub(crate) fn passkey(id: &str, user_id: &str, credential_id: &str) -> PasskeyCredential {
    let mut record = record_of_credential();
    credential_id.clone_into(&mut record.credential_id);
    PasskeyCredential::register(id.to_owned(), user_id.to_owned(), record, "Phone", start())
}

/// The credential store of an account that other requests change while a removal runs: the
/// passkeys that a recount finds are the ones that `after_delete` says.
#[derive(Debug)]
pub(crate) struct Racing {
    pub(crate) inner: Arc<MemoryCredentials>,
    /// What a read after the removal finds instead of the stored rows.
    pub(crate) after_delete: Option<Vec<PasskeyCredential>>,
    pub(crate) deleted: Mutex<bool>,
    /// The removal finds nothing: another request removed the passkey first.
    pub(crate) already_gone: bool,
}

#[async_trait]
impl PasskeyCredentialStore for Racing {
    async fn save_if_password(
        &self,
        credential: &PasskeyCredential,
        expected_password_hash: &str,
    ) -> Result<GuardedSave, PasskeyStoreError> {
        self.inner
            .save_if_password(credential, expected_password_hash)
            .await
    }

    async fn save(&self, credential: &PasskeyCredential) -> Result<bool, PasskeyStoreError> {
        self.inner.save(credential).await
    }

    async fn record_usage(
        &self,
        credential: &PasskeyCredential,
        expected: PasskeyUsage,
    ) -> Result<bool, PasskeyStoreError> {
        self.inner.record_usage(credential, expected).await
    }

    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError> {
        *locked(&self.deleted) = true;
        if self.already_gone {
            return Ok(false);
        }
        self.inner.delete(id).await
    }

    async fn delete_by_user_id(&self, user_id: &str) -> Result<u64, PasskeyStoreError> {
        self.inner.delete_by_user_id(user_id).await
    }

    async fn find_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<Option<PasskeyCredential>, PasskeyStoreError> {
        self.inner.find_by_credential_id(credential_id).await
    }

    async fn find_by_user_id(
        &self,
        user_id: &str,
    ) -> Result<Vec<PasskeyCredential>, PasskeyStoreError> {
        let deleted = *locked(&self.deleted);
        match (&self.after_delete, deleted) {
            (Some(rows), true) => Ok(rows.clone()),
            _ => self.inner.find_by_user_id(user_id).await,
        }
    }

    async fn exists_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<bool, PasskeyStoreError> {
        self.inner.exists_by_credential_id(credential_id).await
    }
}

/// Wraps the credential store of a rig into one with a race.
pub(crate) type RaceOf = fn(Arc<MemoryCredentials>) -> Racing;

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) user: UserRecord,
    pub(crate) credentials: MemoryCredentials,
    pub(crate) identities: MemoryIdentities,
    pub(crate) events: RecordedEvents,
    pub(crate) step_up: StepUp,
    /// Replaces the credential store by one with a race.
    pub(crate) race: Option<RaceOf>,
    pub(crate) users_empty: bool,
    /// The time of the clock; the start of the tests when `None`.
    pub(crate) now: Option<std::time::SystemTime>,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            user: user_record(USER_ID, EMAIL),
            credentials: MemoryCredentials::default(),
            identities: MemoryIdentities::default(),
            events: RecordedEvents::default(),
            step_up: recent(),
            race: None,
            users_empty: false,
            now: None,
        }
    }
}

/// Everything a test looks at.
pub(crate) struct Rig {
    pub(crate) handler: PasskeyManagementHandler,
    pub(crate) credentials: Arc<MemoryCredentials>,
    pub(crate) events: Arc<RecordedEvents>,
    pub(crate) audit: Arc<RecordedAudit>,
}

impl Parts {
    /// The rig over these parts.
    pub(crate) fn rig(self) -> Rig {
        let credentials = Arc::new(self.credentials);
        let events = Arc::new(self.events);
        let audit = Arc::new(RecordedAudit::default());
        let store: Arc<dyn PasskeyCredentialStore> = match self.race {
            Some(race) => Arc::new(race(Arc::<MemoryCredentials>::clone(&credentials))),
            None => Arc::<MemoryCredentials>::clone(&credentials),
        };
        let users = if self.users_empty {
            InMemoryUsers::new()
        } else {
            InMemoryUsers::new().with(self.user)
        };
        let handler = PasskeyManagementHandler::new(PasskeyManagementPorts {
            users: Arc::new(users),
            credentials: store,
            identities: Arc::new(self.identities),
            step_up: self.step_up,
            events: Arc::<RecordedEvents>::clone(&events),
            events_topic: TOPIC.to_owned(),
            audit: Arc::<RecordedAudit>::clone(&audit),
            clock: Arc::new(FakeClock::at(self.now.unwrap_or_else(start))),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        });
        Rig {
            handler,
            credentials,
            events,
            audit,
        }
    }
}

impl Rig {
    /// Puts `passkeys` into the credential store.
    pub(crate) fn with(self, passkeys: impl IntoIterator<Item = PasskeyCredential>) -> Self {
        locked(&self.credentials.rows).extend(passkeys);
        self
    }

    /// The messages of the outbox.
    pub(crate) fn messages(&self) -> Vec<OutboxMessage> {
        self.events.all()
    }
}
