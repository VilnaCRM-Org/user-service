//! The pending change of the e-mail address of an account, and the ports that issue and settle it.
//!
//! An update that names another address leaves the account on its current address and issues one
//! request: a confirmation token, mailed to the new address, and a cancellation token, mailed to
//! the old one. Both are `EMAIL_CHANGE_TOKEN_BYTES` (32) random bytes written as hexadecimal digits,
//! kept only as their SHA-256 digests, and valid for 24 hours. An account has at most one request:
//! a newer one replaces the older one, and a request with a lower `sequence` than the stored one
//! never replaces it. The sequence is the counter `users.email_change_seq`, which every request,
//! withdrawal and cancellation of the account bumps under the lock of its row, so a request is
//! the current one only while the counter still has the value it was written with.
//!
//! A token is single-use: settling a request takes its row with one `DELETE .. RETURNING`, so of
//! several parallel confirmations exactly one finds it.

use std::time::{Duration, SystemTime};

use shared_domain::port::mail::MailIntent;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Classified, ErrorClass, Uuid};

use crate::session::RevokedCount;
use crate::user::{EventContext, User};

/// How long a request stays valid: `+24 hours` in PHP.
pub const REQUEST_LIFETIME: Duration = Duration::from_hours(24);

/// How many random bytes each of the two tokens has.
pub const TOKEN_BYTES: usize = 32;

/// Which of the two tokens of a request is presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    /// The token mailed to the new address: it applies the change.
    Confirm,
    /// The token mailed to the old address: it withdraws the change.
    Cancel,
}

/// A pending e-mail change, as it is stored: only the digests of its tokens, never the tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailChangeRequest {
    /// The SHA-256 digest of the confirmation token, as 64 lower-case hexadecimal digits.
    pub confirmation_token_hash: String,
    /// The SHA-256 digest of the cancellation token.
    pub cancellation_token_hash: String,
    /// The account the request belongs to.
    pub user_id: Uuid,
    /// The address of the account when the change was requested.
    pub old_email: String,
    /// The address the account moves to.
    pub new_email: String,
    /// When the request stops being valid.
    pub expires_at: SystemTime,
    /// When the request was made.
    pub created_at: SystemTime,
    /// The value of the counter of the account when the request was written. The store assigns it
    /// under the lock of the account; a request that is only issued carries 0.
    pub sequence: i64,
}

/// The digests and the addresses of a new request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestedChange {
    /// The digest of the confirmation token.
    pub confirmation_token_hash: String,
    /// The digest of the cancellation token.
    pub cancellation_token_hash: String,
    /// The account.
    pub user_id: Uuid,
    /// The current address.
    pub old_email: String,
    /// The address the account moves to.
    pub new_email: String,
}

impl EmailChangeRequest {
    /// A request made at `now`, valid for [`REQUEST_LIFETIME`].
    #[must_use]
    pub fn issue(change: RequestedChange, now: SystemTime) -> Self {
        Self {
            confirmation_token_hash: change.confirmation_token_hash,
            cancellation_token_hash: change.cancellation_token_hash,
            user_id: change.user_id,
            old_email: change.old_email,
            new_email: change.new_email,
            expires_at: now.checked_add(REQUEST_LIFETIME).unwrap_or(now),
            created_at: now,
            sequence: 0,
        }
    }

    /// Whether `now` is past the end of the request (`expiresAt < now` in PHP).
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        self.expires_at < now
    }

    /// What presenting the token of this request does to the account of `view`.
    ///
    /// A request is superseded when a request, a withdrawal or a cancellation has bumped the
    /// counter of the account since it was written, or when its address is no longer the pending
    /// one. Only a confirmation looks at the expiry and at whether another account owns the
    /// address, in the order of PHP.
    #[must_use]
    pub fn verdict(&self, kind: RequestKind, view: &AccountView<'_>) -> Verdict {
        if view.sequence != self.sequence || view.pending_email != Some(self.new_email.as_str()) {
            return Verdict::Superseded;
        }
        match kind {
            RequestKind::Confirm if self.is_expired(view.now) => Verdict::Expired,
            RequestKind::Confirm if view.address_taken => Verdict::Taken,
            RequestKind::Confirm | RequestKind::Cancel => Verdict::Apply,
        }
    }
}

/// What a request is judged against.
#[derive(Debug, Clone, Copy)]
pub struct AccountView<'a> {
    /// The pending address of the account.
    pub pending_email: Option<&'a str>,
    /// The counter `email_change_seq` of the account.
    pub sequence: i64,
    /// Whether another account owns the address of the request.
    pub address_taken: bool,
    /// The current time.
    pub now: SystemTime,
}

/// What presenting a token does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The request is not the current one of the account: the token is spent and nothing changes.
    Superseded,
    /// The request ran out: the pending address is dropped.
    Expired,
    /// Another account owns the address: the pending address is dropped.
    Taken,
    /// The token does what it is for.
    Apply,
}

/// A new request with the mails that carry its tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailChangeIssue {
    /// The request to store.
    pub request: EmailChangeRequest,
    /// The mail to the new address and the notice to the old one.
    pub mails: Vec<MailIntent>,
}

/// What an update does to the request of the account.
#[derive(Debug, Clone, Copy)]
pub enum EmailChangeWrite<'a> {
    /// The change does not concern the address (the first password): a request stays as it is.
    Keep,
    /// The update keeps the address: a request that is still pending is withdrawn.
    Withdraw,
    /// The update names another address: the request replaces the one of the account.
    Replace(&'a EmailChangeIssue),
}

/// The envelopes and the mails that settling a request writes with it.
#[derive(Debug, Clone, Default)]
pub struct Writes {
    /// The envelopes of the events.
    pub outbox: Vec<OutboxMessage>,
    /// The mails to deliver.
    pub mails: Vec<MailIntent>,
}

/// An event could not be put in an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an event of the e-mail change could not be written")]
pub struct EventsFailed;

/// The token that is presented.
#[derive(Debug, Clone, Copy)]
pub struct Claim<'a> {
    /// Which token it is.
    pub kind: RequestKind,
    /// The SHA-256 digest of the presented token.
    pub token_hash: &'a str,
    /// The current time.
    pub now: SystemTime,
    /// The identity and the time of the events.
    pub context: EventContext,
}

/// An account after its request was applied, for the events that go with it.
#[derive(Debug)]
pub struct Applied<'a> {
    /// Which token was presented.
    pub kind: RequestKind,
    /// The account as it is now; the events of the change are recorded on it.
    pub user: &'a mut User,
    /// The address the account had before.
    pub previous_email: &'a str,
    /// What the confirmation revoked; nothing for a cancellation.
    pub revoked: RevokedCount,
}

/// Builds what the settlement writes from the account it changed.
pub type SettleWrites<'a> = &'a (dyn Fn(Applied<'_>) -> Result<Writes, EventsFailed> + Send + Sync);

/// How a presented token ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    /// No request has the token (or its account is gone).
    NotFound,
    /// The request was not the current one of the account; its token is spent.
    Superseded,
    /// The request ran out; the pending address was dropped.
    Expired,
    /// Another account owns the address; the pending address was dropped.
    Taken,
    /// The address of the account with this identifier was replaced, the account confirmed and its
    /// sessions revoked.
    Confirmed(Uuid),
    /// The pending address was dropped.
    Cancelled,
}

/// Why a token could not be settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EmailChangeError {
    /// An event could not be written, so nothing was stored.
    #[error(transparent)]
    Events(#[from] EventsFailed),
    /// The store failed, so nothing was stored.
    #[error("the e-mail change store is unavailable")]
    Unavailable,
}

impl Classified for EmailChangeError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Events(_) => ErrorClass::Internal,
            Self::Unavailable => ErrorClass::Transient,
        }
    }
}

/// Settles the requests of the accounts.
#[async_trait::async_trait]
pub trait EmailChangeStore: std::fmt::Debug + Send + Sync {
    /// The account that the token of `kind` with the digest `token_hash` belongs to, without using
    /// the token up.
    ///
    /// # Errors
    ///
    /// [`EmailChangeError::Unavailable`] when the store fails.
    async fn owner(
        &self,
        kind: RequestKind,
        token_hash: &str,
    ) -> Result<Option<Uuid>, EmailChangeError>;

    /// Takes the request of the token, judges it against its account and writes the outcome, the
    /// revocation of the sessions of a confirmation and `writes` in one transaction. A request that
    /// ran out, whose address is taken or that is superseded is spent all the same: its row goes
    /// and the outcome is committed before the caller answers.
    ///
    /// # Errors
    ///
    /// [`EmailChangeError::Events`] when `writes` fails and [`EmailChangeError::Unavailable`] when
    /// the store fails; nothing is stored then, and the token still works.
    async fn settle(
        &self,
        claim: &Claim<'_>,
        writes: SettleWrites<'_>,
    ) -> Result<Settlement, EmailChangeError>;
}

#[cfg(test)]
mod tests;
