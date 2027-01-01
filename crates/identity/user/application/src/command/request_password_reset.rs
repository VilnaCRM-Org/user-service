//! Requests a password reset (`RequestPasswordResetCommandHandler`, the rate-limit decorator in
//! front of it, and the reset mail of `PasswordResetRequestedEventSubscriber`).
//!
//! Whether the address belongs to an account never shows: the request is counted against the
//! limit of its address first, every request generates and digests a token, and only an address
//! with exactly one account goes on to store that token with its events and its mail intent. The
//! caller answers 204 in every case, so a client learns nothing but the limit, which counts
//! unknown addresses too.
//!
//! The storing runs after the answer, on a task of its own, so that the time of the answer does
//! not tell a known address from an unknown one (CWE-208). The tasks that are alive at once are
//! bounded: a request that finds every permit taken is answered as any other and logged as
//! dropped, without the address. A store that fails is logged, without the address, and the
//! request is not retried: the caller has been answered, as for an unknown address, and asks
//! again. A graceful stop of the server drains these tasks ([`PendingStores::drain`]) within its
//! grace period; a task that is still running when that period ends is dropped with the runtime,
//! as one that was never started: nothing is stored and the caller asks again.
//!
//! The token, its two events and the intent of the mail are stored in one transaction, so a
//! request that is visible has its mail queued and a failed one leaves nothing behind. The mail
//! carries the token and a link; the database keeps only the SHA-256 digest of the token.

pub mod error;
pub mod mail;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tracing::Instrument as _;

use serde_json::json;
use shared_application::outbox::user_event_message;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Command, CommandHandler, Counter,
    DomainEvent, Metrics, Uuid, UuidGenerator,
};
use user_domain::credential::{TokenGenerator, TokenHash};
use user_domain::password_reset::{
    Admission, PasswordResetEmailSent, PasswordResetIssue, PasswordResetLimiter,
    PasswordResetRequested, PasswordResetStore, PasswordResetToken,
};
use user_domain::user::{User, UserRepository, normalize_email};

use crate::audit;
pub use error::RequestPasswordResetError;

/// Requests a password reset for an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestPasswordReset {
    /// The address, trimmed and in lower case.
    pub email: String,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl RequestPasswordReset {
    /// The command for `email`, which is trimmed and lower-cased as the PHP limiter and the
    /// lookup of the address did, from the client `client_address`.
    #[must_use]
    pub fn new(email: &str, client_address: &str) -> Self {
        Self {
            email: normalize_email(email),
            client_address: client_address.to_owned(),
        }
    }
}

impl Command for RequestPasswordReset {
    type Error = RequestPasswordResetError;
    const NAME: &'static str = "RequestPasswordReset";
}

/// What the handler needs from the outside.
#[derive(Debug, Clone)]
pub struct RequestPasswordResetPorts {
    /// The users, to find the owner of the address.
    pub users: Arc<dyn UserRepository>,
    /// Counts the requests of an address.
    pub limiter: Arc<dyn PasswordResetLimiter>,
    /// Stores the token, its events and its mail.
    pub store: Arc<dyn PasswordResetStore>,
    /// Generates the reset token.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Digests the reset token.
    pub token_hash: Arc<dyn TokenHash>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// Where `user_service_password_reset_requests_total` is counted.
    pub metrics: Arc<dyn Metrics>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
}

/// Settings of the handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestPasswordResetSettings {
    /// The origin the links of the mail are built on.
    pub frontend_base_url: String,
    /// The topic of the events of the users.
    pub events_topic: String,
    /// How many random bytes a token has (`PASSWORD_RESET_TOKEN_LENGTH`).
    pub token_bytes: usize,
    /// How long a token stays valid (`PASSWORD_RESET_TOKEN_EXPIRATION_HOURS`).
    pub token_lifetime: Duration,
    /// How many stores may run in the background at once; a request beyond it is dropped.
    pub max_pending_stores: usize,
}

/// The stores that run after their request was answered.
#[derive(Debug, Clone)]
pub struct PendingStores {
    permits: Arc<Semaphore>,
    limit: u32,
}

impl PendingStores {
    fn new(limit: usize) -> Self {
        // More permits than the semaphore takes all at once would make the drain incomplete.
        let limit = u32::try_from(limit).unwrap_or(u32::MAX);
        Self {
            permits: Arc::new(Semaphore::new(usize::try_from(limit).unwrap_or_default())),
            limit,
        }
    }

    /// Completes when every store that runs has ended; no store starts after that.
    pub async fn drain(&self) {
        // The semaphore is closed by this drain only, so a closed one was drained already.
        if let Ok(every_permit) = self.permits.acquire_many(self.limit).await {
            self.permits.close();
            drop(every_permit);
        }
    }
}

/// Handles [`RequestPasswordReset`].
#[derive(Debug, Clone)]
pub struct RequestPasswordResetHandler {
    ports: RequestPasswordResetPorts,
    settings: RequestPasswordResetSettings,
    pending: PendingStores,
}

impl RequestPasswordResetHandler {
    /// The handler over `ports`.
    #[must_use]
    pub fn new(ports: RequestPasswordResetPorts, settings: RequestPasswordResetSettings) -> Self {
        let pending = PendingStores::new(settings.max_pending_stores);
        Self {
            ports,
            settings,
            pending,
        }
    }

    /// The stores of this handler and of its clones, for the shutdown to drain.
    #[must_use]
    pub fn pending_stores(&self) -> PendingStores {
        self.pending.clone()
    }

    async fn request(
        &self,
        command: RequestPasswordReset,
    ) -> Result<(), RequestPasswordResetError> {
        let admission = self.ports.limiter.admit(&command.email).await?;
        if admission == Admission::Limited {
            return Err(RequestPasswordResetError::RateLimited);
        }
        let user = self.owner(&command.email).await?;
        // The token is made and digested for every address, so that an unknown one does the same
        // work with the random source and the hash as a known one (CWE-208).
        let secret = self.ports.tokens.generate(self.settings.token_bytes);
        let digest = self.ports.token_hash.digest(&secret);
        let Some(user) = user else {
            return Ok(());
        };
        // The write is the one step that takes visibly longer for a known address, so it runs
        // after the answer: both cases return after the limiter, the lookup and the token.
        let Ok(permit) = Arc::clone(&self.pending.permits).try_acquire_owned() else {
            tracing::warn!("a password-reset request was dropped: too many stores are pending");
            return Ok(());
        };
        let handler = self.clone();
        // In the span of the request, so that its lines carry the trace id of the request.
        let store = async move {
            let _permit = permit;
            let stored = handler.store_issue(&user, &secret, digest, &command.client_address);
            if let Err(error) = stored.await {
                // The error names the step that failed, never the address or the token.
                tracing::warn!(%error, "a password-reset request could not be stored");
            }
        };
        tokio::spawn(store.in_current_span());
        Ok(())
    }

    /// Stores the token with its events and its mail, then counts and audits the request.
    async fn store_issue(
        &self,
        user: &User,
        secret: &str,
        digest: String,
        client_address: &str,
    ) -> Result<(), RequestPasswordResetError> {
        let issue = self.issue(user, secret, digest)?;
        self.ports.store.issue(&issue).await?;
        self.ports
            .metrics
            .increment(Counter::PasswordResetRequests, &[]);
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(
                AuditKind::PasswordResetRequested,
                AuditSubject::User(user.id()),
            ),
            client_address,
        ));
        Ok(())
    }

    /// The only account of the address; two accounts that differ in case only count as none, as
    /// in PHP (`DuplicateEmailException` is treated as a missing user).
    async fn owner(&self, email: &str) -> Result<Option<User>, RequestPasswordResetError> {
        let exact = self.ports.users.find_by_email(email).await?;
        let mut matching = self
            .ports
            .users
            .find_by_email_case_insensitive(email)
            .await?;
        if matching.len() > 1 {
            return Ok(None);
        }
        Ok(exact.or_else(|| matching.pop()))
    }

    fn issue(
        &self,
        user: &User,
        secret: &str,
        digest: String,
    ) -> Result<PasswordResetIssue, RequestPasswordResetError> {
        let now = self.ports.clock.now();
        let event_id = self.ports.ids.generate();
        let url = mail::reset_url(&self.settings.frontend_base_url, secret);
        Ok(PasswordResetIssue {
            email: user.email().to_owned(),
            outbox: self.outbox(user.id(), event_id, now)?,
            mails: vec![mail::reset_intent(
                event_id,
                user.email(),
                secret,
                url,
                digest.clone(),
            )],
            token: PasswordResetToken::issue(digest, user.id(), now, self.settings.token_lifetime),
        })
    }

    /// The envelopes of the two events of the request: the id of the user and the event name,
    /// never the address or the token. Both carry the id of the mail intent, and differ in their
    /// type.
    fn outbox(
        &self,
        user_id: Uuid,
        event_id: Uuid,
        occurred_at: std::time::SystemTime,
    ) -> Result<Vec<OutboxMessage>, RequestPasswordResetError> {
        let data = json!({ "userId": user_id.to_string() });
        let requested = PasswordResetRequested {
            event_id,
            occurred_at,
            user_id,
        };
        let sent = PasswordResetEmailSent {
            event_id,
            occurred_at,
            user_id,
        };
        let events: [&dyn DomainEvent; 2] = [&requested, &sent];
        events
            .into_iter()
            .map(|event| {
                user_event_message(&self.settings.events_topic, event, &data)
                    .map_err(RequestPasswordResetError::Event)
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl CommandHandler<RequestPasswordReset> for RequestPasswordResetHandler {
    async fn handle(&self, command: RequestPasswordReset) -> Result<(), RequestPasswordResetError> {
        self.request(command).await
    }
}

#[cfg(test)]
mod tests;
