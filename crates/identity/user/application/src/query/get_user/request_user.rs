//! The account that the session gate loaded for the request, kept for the reads of the same request.
//!
//! The gate of an authenticated request loads the account of the token to see that it still exists,
//! and the handler of `me` and of the list of users then reads the same account again. The gate puts
//! what it loaded in a task-local for the length of the request, and [`UserReader::own`] takes it
//! from there instead of asking the repository a second time. Nothing outlives the request, and
//! only a read of the caller's own record uses it: the reads that follow a write
//! ([`UserReader::item`] answers the update, the avatar and the resend) always go to the repository.
//!
//! [`UserReader::own`]: super::UserReader::own
//! [`UserReader::item`]: super::UserReader::item

use std::sync::Arc;

use user_domain::user::User;

tokio::task_local! {
    static LOADED: RequestUser;
}

/// The account of a token as the gate loaded it, with the subject it was loaded for.
#[derive(Debug, Clone)]
pub struct RequestUser {
    subject: String,
    user: Arc<User>,
}

impl RequestUser {
    /// The account `user`, loaded by its identifier `subject`.
    #[must_use]
    pub fn new(subject: &str, user: User) -> Self {
        Self {
            subject: subject.to_owned(),
            user: Arc::new(user),
        }
    }

    /// Runs `future` with this account available to [`RequestUser::loaded_for`].
    pub async fn scope<F: Future>(self, future: F) -> F::Output {
        LOADED.scope(self, future).await
    }

    /// The account that the gate loaded for `subject`, when the current request has one.
    #[must_use]
    pub fn loaded_for(subject: &str) -> Option<Arc<User>> {
        LOADED
            .try_with(|loaded| (loaded.subject == subject).then(|| Arc::clone(&loaded.user)))
            .ok()
            .flatten()
    }
}

#[cfg(test)]
mod tests;
