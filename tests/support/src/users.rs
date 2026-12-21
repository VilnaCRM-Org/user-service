//! User repository double.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use shared_domain::Uuid;
use user_domain::user::{
    SavedUser, User, UserColumn, UserRecord, UserRepository, UserRepositoryError, normalize_email,
};

/// An in-memory user repository.
///
/// It keeps the stored state of each user by identifier and looks the address up in its normalised
/// form, as the PostgreSQL repository does. A double built with [`InMemoryUsers::failing`] answers
/// [`UserRepositoryError::Unavailable`] to every call.
#[derive(Debug, Default)]
pub struct InMemoryUsers {
    records: Mutex<BTreeMap<Uuid, UserRecord>>,
    failing: bool,
}

impl InMemoryUsers {
    /// A working repository without users.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A repository that answers [`UserRepositoryError::Unavailable`] to every call.
    #[must_use]
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    /// The same repository with `record` stored.
    #[must_use]
    pub fn with(self, record: UserRecord) -> Self {
        self.lock().insert(record.id, record);
        self
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<Uuid, UserRecord>> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self) -> Result<(), UserRepositoryError> {
        if self.failing {
            Err(UserRepositoryError::Unavailable)
        } else {
            Ok(())
        }
    }

    fn matching(&self, keep: impl Fn(&UserRecord) -> bool) -> Vec<User> {
        self.lock()
            .values()
            .filter(|record| keep(record))
            .cloned()
            .map(User::restore)
            .collect()
    }
}

#[async_trait]
impl UserRepository for InMemoryUsers {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        self.check()?;
        let duplicate = self.lock().values().any(|record| {
            record.id != user.id() && normalize_email(&record.email) == user.normalized_email()
        });
        if duplicate {
            return Err(UserRepositoryError::DuplicateEmail {
                email: user.email().to_owned(),
            });
        }
        let previous = self
            .lock()
            .insert(user.id(), user.record().clone())
            .map(|record| record.email);
        Ok(SavedUser {
            previous_email: previous,
        })
    }

    async fn update_column(
        &self,
        user: &User,
        column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        self.check()?;
        if let Some(stored) = self.lock().get_mut(&user.id()) {
            match column {
                UserColumn::AvatarKey => stored.avatar_key = user.record().avatar_key.clone(),
                UserColumn::PasswordHash { replacing } => {
                    if stored.password_hash == replacing {
                        stored.password_hash = user.password_hash().to_owned();
                    }
                }
                UserColumn::TwoFactorSecret => {
                    stored.two_factor_secret = user.record().two_factor_secret.clone();
                    stored.last_accepted_totp_timestep = user.record().last_accepted_totp_timestep;
                }
            }
        }
        Ok(())
    }

    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.check()?;
        self.lock().remove(&user.id());
        Ok(())
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.check()?;
        let Ok(id) = Uuid::parse(id) else {
            return Ok(None);
        };
        Ok(self.lock().get(&id).cloned().map(User::restore))
    }

    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.check()?;
        Ok(self
            .matching(|record| record.email == email)
            .into_iter()
            .next())
    }

    async fn find_by_email_case_insensitive(
        &self,
        email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        self.check()?;
        let wanted = normalize_email(email);
        Ok(self.matching(|record| normalize_email(&record.email) == wanted))
    }

    async fn find_by_emails(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        self.check()?;
        let wanted: Vec<String> = emails.iter().map(|email| normalize_email(email)).collect();
        Ok(self.matching(|record| wanted.contains(&normalize_email(&record.email))))
    }
}

/// The stored state of a confirmed user with `id`, to put in a double.
#[must_use]
pub fn record(id: &str, email: &str) -> UserRecord {
    UserRecord {
        id: Uuid::parse(id).unwrap_or_else(|_invalid| Uuid::from_uuid(uuid::Uuid::nil())),
        email: email.to_owned(),
        initials: "AB".to_owned(),
        password_hash: "hash".to_owned(),
        confirmed: true,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: Some(true),
        pending_email: None,
        avatar_key: None,
    }
}

#[cfg(test)]
mod tests;
