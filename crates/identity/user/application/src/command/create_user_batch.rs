//! Registers many users at once (`RegisterUserBatchCommandHandler`).
//!
//! The batch is all or nothing: every new account with its confirmation token, its `UserRegistered`
//! event and its mail intent is stored by one transaction, so a failure at any of them leaves no
//! row behind. An address that an account owns already is not registered again: the existing
//! account is returned in its place and no event is written for it.

use futures_util::future::try_join_all;
use std::sync::{Arc, Mutex, PoisonError};

use shared_domain::{Command, CommandHandler, Counter};
use user_domain::confirmation::Registration;
use user_domain::user::User;

use crate::command::create_user::{CreateUser, CreateUserError, CreateUserHandler};
use crate::query::get_user::{AvatarUrls, UserView};

/// Where the handler leaves the accounts of the batch, in the order of the request.
///
/// The command bus returns no value, so the caller keeps one clone of the outcome and reads the
/// accounts from it once the command succeeded.
#[derive(Debug, Clone, Default)]
pub struct BatchOutcome(Arc<Mutex<Option<Vec<UserView>>>>);

impl BatchOutcome {
    /// An outcome that holds nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn put(&self, users: Vec<UserView>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(users);
    }

    /// The accounts of the batch, or none when the command did not run to its end.
    #[must_use]
    pub fn take(&self) -> Option<Vec<UserView>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Registers a batch of users whose input satisfies every rule and whose addresses differ.
#[derive(Debug, Clone)]
pub struct CreateUserBatch {
    /// The registrations, in the order of the request.
    pub users: Vec<CreateUser>,
    /// Receives the accounts of the batch.
    pub outcome: BatchOutcome,
}

impl Command for CreateUserBatch {
    type Error = CreateUserError;
    const NAME: &'static str = "CreateUserBatch";
}

/// Handles [`CreateUserBatch`] on top of the handler of a single registration.
#[derive(Debug, Clone)]
pub struct CreateUserBatchHandler {
    single: CreateUserHandler,
    avatars: AvatarUrls,
}

impl CreateUserBatchHandler {
    /// The handler that prepares each registration with `single` and shows existing accounts with
    /// the avatar URLs of `avatars`.
    #[must_use]
    pub const fn new(single: CreateUserHandler, avatars: AvatarUrls) -> Self {
        Self { single, avatars }
    }

    async fn existing(&self, users: &[CreateUser]) -> Result<Vec<User>, CreateUserError> {
        let emails: Vec<String> = users.iter().map(|user| user.email.clone()).collect();
        Ok(self.single.ports().users.find_by_emails(&emails).await?)
    }

    async fn register(&self, command: CreateUserBatch) -> Result<(), CreateUserError> {
        if command.users.is_empty() {
            command.outcome.put(Vec::new());
            return Ok(());
        }
        let known = self.existing(&command.users).await?;
        let mut views = Vec::with_capacity(command.users.len());
        let mut new_users = Vec::new();
        for user in command.users {
            if let Some(owner) = known
                .iter()
                .find(|owner| owner.normalized_email() == user.email)
            {
                views.push(UserView::of(owner, None, &self.avatars));
                continue;
            }
            views.push(user.view());
            new_users.push(user);
        }
        // The passwords are hashed side by side; the hasher bounds how many run at once.
        let registrations =
            try_join_all(new_users.into_iter().map(|user| self.single.prepare(user))).await?;
        self.store(&registrations).await?;
        command.outcome.put(views);
        Ok(())
    }

    async fn store(&self, registrations: &[Registration]) -> Result<(), CreateUserError> {
        if registrations.is_empty() {
            return Ok(());
        }
        let ports = self.single.ports();
        ports.registrations.register_all(registrations).await?;
        for _registered in registrations {
            ports.metrics.increment(Counter::UsersRegistered, &[]);
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl CommandHandler<CreateUserBatch> for CreateUserBatchHandler {
    async fn handle(&self, command: CreateUserBatch) -> Result<(), CreateUserError> {
        self.register(command).await
    }
}

#[cfg(test)]
mod tests;
