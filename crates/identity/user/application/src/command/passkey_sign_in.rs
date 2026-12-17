//! Signs a user in with a passkey.
//!
//! The PHP service split this over `StartPasskeySignInCommandHandler`,
//! `CompletePasskeySignInCommandHandler`, `PasskeySignInValidator`,
//! `PasskeyAccountLockoutValidator` and `PasskeyAuthenticationIssuer`.
//!
//! The sign-in has two steps. `start` makes the WebAuthn request options with no allowed
//! credentials, so that an authenticator offers its discoverable credentials and the answer has the
//! same shape for an address that has an account and one that has none, and stores them as a
//! challenge of the purpose `authentication` that remembers the address, the account it belongs to
//! (when there is exactly one) and whether to remember the sign-in.
//! `complete` claims the challenge once, looks up the credential and checks that it belongs to the
//! account of the challenge, refuses a locked account, verifies the assertion and advances the
//! stored counter; then it opens a session or, for an account with two-factor authentication,
//! stores the step that waits for the second factor. Like `signInUser` it hands tokens back, which a
//! command may not do, so it is a use case that the REST and the GraphQL adapter call, not a
//! command on the bus.
//!
//! As in PHP a failed assertion is an event, not a count: the lockout is read here and counted by
//! the password sign-in only.

pub mod error;

use std::net::IpAddr;
use std::sync::Arc;

use serde_json::Value;
use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, UuidGenerator};
use user_domain::lockout::LockoutStore;
use user_domain::passkey::{
    ChallengeContext, PasskeyChallenge, PasskeyChallengeStore, PasskeyCredential,
    PasskeyCredentialStore, PasskeyError, PasskeyPurpose, PasskeyVerifier,
};
use user_domain::session::ClientContext;
use user_domain::user::{User, UserRepository, normalize_email};

use super::sign_in::session::{IssuedTokens, SessionIssuer, SessionPorts, SessionSettings};
use super::sign_in::unknown_subject;
pub use error::{PasskeySignInError, PasskeySignInFailure};

/// The reason the audit channel gives a failed passkey sign-in.
const REASON_INVALID_PASSKEY: &str = "invalid_passkey";

/// What a client asks for to start a sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartPasskeySignIn {
    /// The e-mail address as the client wrote it.
    pub email: String,
    /// Whether the client asks to stay signed in.
    pub remember_me: bool,
}

/// What the client needs to use its credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedPasskeySignIn {
    /// The identifier of the challenge, which the client sends back.
    pub challenge_id: String,
    /// The `publicKey` request options.
    pub public_key: Value,
}

/// What a client sends to finish a sign-in.
#[derive(Clone, PartialEq, Eq)]
pub struct CompletePasskeySignIn {
    /// The identifier of the challenge of the first step.
    pub challenge_id: String,
    /// The assertion the authenticator made, as the browser produced it.
    pub credential: Value,
    /// The address and the user agent of the client.
    pub client: ClientContext,
}

impl std::fmt::Debug for CompletePasskeySignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompletePasskeySignIn")
            .field("challenge_id", &self.challenge_id)
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// How a sign-in with a passkey ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasskeySignedIn {
    /// A session was opened: the client holds its tokens.
    Tokens {
        /// The tokens.
        tokens: IssuedTokens,
        /// Whether the sign-in keeps the session for the long lifetime.
        remember_me: bool,
    },
    /// The account has two-factor authentication: the client holds the id of the pending step.
    TwoFactorPending {
        /// The identifier of the pending step.
        pending_session_id: String,
    },
}

/// What a completion presents, as the checks read it.
struct Presented<'a> {
    challenge: &'a PasskeyChallenge,
    json: String,
    client: &'a ClientContext,
}

/// What the use case reads and writes.
#[derive(Debug, Clone)]
pub struct PasskeySignInPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The challenges of the ceremonies.
    pub challenges: Arc<dyn PasskeyChallengeStore>,
    /// The credentials of the users.
    pub credentials: Arc<dyn PasskeyCredentialStore>,
    /// Makes the options and verifies the assertion.
    pub verifier: Arc<dyn PasskeyVerifier>,
    /// The lock of an account after repeated failed password sign-ins.
    pub lockout: Arc<dyn LockoutStore>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the challenge.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Signs users in with a passkey.
#[derive(Debug, Clone)]
pub struct PasskeySignInHandler {
    ports: PasskeySignInPorts,
    sessions: SessionIssuer,
    audit: Arc<dyn AuditLog>,
}

impl PasskeySignInHandler {
    /// The handler over `ports`, opening sessions through `sessions` with the lifetimes of
    /// `settings` and writing its events to `audit`.
    #[must_use]
    pub fn new(
        ports: PasskeySignInPorts,
        sessions: SessionPorts,
        settings: SessionSettings,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            ports,
            sessions: SessionIssuer::new(sessions, settings),
            audit,
        }
    }

    /// Starts a sign-in: stores a challenge and answers the request options, which are the same
    /// whether the address has an account or not.
    ///
    /// # Errors
    ///
    /// [`PasskeySignInError::Failed`] or [`PasskeySignInError::Passkey`] when a store or the
    /// verifier fails.
    pub async fn start(
        &self,
        request: &StartPasskeySignIn,
    ) -> Result<StartedPasskeySignIn, PasskeySignInError> {
        let email = normalize_email(&request.email);
        let user_id = self.only_account_of(&email).await?;
        let ceremony = self.ports.verifier.start_authentication(&[])?;
        let public_key = serde_json::from_str::<Value>(&ceremony.options)
            .map_err(|error| PasskeySignInFailure::Options(error.to_string()))?;
        let challenge = PasskeyChallenge::issue(
            self.ports.ids.generate().to_string(),
            PasskeyPurpose::Authentication,
            ceremony,
            self.ports.clock.now(),
            self.ports.verifier.challenge_ttl(),
        )
        .with_context(ChallengeContext {
            email: Some(email),
            user_id,
            remember_me: request.remember_me,
            ..ChallengeContext::default()
        });
        self.ports
            .challenges
            .save(&challenge)
            .await
            .map_err(PasskeySignInFailure::Challenges)?;
        Ok(StartedPasskeySignIn {
            challenge_id: challenge.id,
            public_key,
        })
    }

    /// Completes a sign-in: verifies the assertion, advances the counter of the credential and
    /// opens the session, or the step that waits for the second factor.
    ///
    /// The challenge is claimed first and for good: whatever fails after that, the client starts
    /// over with new options.
    ///
    /// # Errors
    ///
    /// [`PasskeySignInError::InvalidChallenge`] for a challenge that is unknown, claimed, expired
    /// or not of a sign-in, [`PasskeySignInError::InvalidCredential`] for a credential that is
    /// unknown, not the account's of the challenge or that does not verify,
    /// [`PasskeySignInError::Passkey`] for a payload that is not an assertion,
    /// [`PasskeySignInError::Locked`] for a locked account,
    /// [`PasskeySignInError::Unavailable`] while the lockout store is down and
    /// [`PasskeySignInError::Failed`] when another dependency fails. No session is created for any
    /// of them.
    pub async fn complete(
        &self,
        request: &CompletePasskeySignIn,
    ) -> Result<PasskeySignedIn, PasskeySignInError> {
        let now = self.ports.clock.now();
        let challenge = self
            .ports
            .challenges
            .claim_active(&request.challenge_id, PasskeyPurpose::Authentication, now)
            .await
            .map_err(PasskeySignInFailure::Challenges)?
            .ok_or(PasskeySignInError::InvalidChallenge)?;
        let presented = Presented {
            challenge: &challenge,
            json: request.credential.to_string(),
            client: &request.client,
        };
        let (stored, owner) = self.credential_and_owner(&presented).await?;
        self.verify_and_record(&presented, &stored, &owner).await?;
        self.forget(&challenge).await;
        let remember_me = challenge.context.remember_me;
        if owner.is_two_factor_enabled() {
            let pending_session_id = self
                .sessions
                .begin_two_factor_for(&owner, remember_me)
                .await
                .map_err(PasskeySignInFailure::Pending)?;
            return Ok(PasskeySignedIn::TwoFactorPending { pending_session_id });
        }
        let (session_id, tokens) = self
            .sessions
            .open_for(&owner, &request.client, remember_me)
            .await
            .map_err(PasskeySignInFailure::Session)?;
        self.audit(
            AuditEvent::new(AuditKind::SigninSuccess, AuditSubject::User(owner.id()))
                .with_session(session_id),
            &request.client,
        );
        Ok(PasskeySignedIn::Tokens {
            tokens,
            remember_me,
        })
    }

    /// The only account of `email`; two accounts that differ in case only count as none, so that
    /// the answer keeps its shape.
    async fn only_account_of(&self, email: &str) -> Result<Option<String>, PasskeySignInError> {
        let mut found = self
            .ports
            .users
            .find_by_email_case_insensitive(email)
            .await
            .map_err(PasskeySignInFailure::Users)?;
        if found.len() == 1 {
            Ok(found.pop().map(|user| user.id().to_string()))
        } else {
            Ok(None)
        }
    }

    /// The credential of the assertion and its owner, who must be the account of the challenge
    /// and must not be locked.
    async fn credential_and_owner(
        &self,
        presented: &Presented<'_>,
    ) -> Result<(PasskeyCredential, User), PasskeySignInError> {
        let challenge = presented.challenge;
        let email = challenge.context.email.as_deref().unwrap_or_default();
        let credential_id = self.ports.verifier.credential_id(&presented.json)?;
        let stored = self
            .ports
            .credentials
            .find_by_credential_id(&credential_id)
            .await
            .map_err(PasskeySignInFailure::Credentials)?;
        let Some(stored) = stored.filter(|stored| {
            challenge
                .context
                .user_id
                .as_deref()
                .is_some_and(|user_id| !user_id.is_empty() && user_id == stored.user_id)
        }) else {
            return Err(self.failed(unknown_subject(email), presented.client));
        };
        let owner = self
            .ports
            .users
            .find_by_id(&stored.user_id)
            .await
            .map_err(PasskeySignInFailure::Users)?;
        let Some(owner) = owner else {
            return Err(self.failed(unknown_subject(email), presented.client));
        };
        self.assert_not_locked(&owner, presented.client).await?;
        Ok((stored, owner))
    }

    /// Refuses a locked account with the answer and the event of a locked password sign-in.
    async fn assert_not_locked(
        &self,
        owner: &User,
        client: &ClientContext,
    ) -> Result<(), PasskeySignInError> {
        let email = normalize_email(owner.email());
        if !self.ports.lockout.is_locked(&email).await? {
            return Ok(());
        }
        self.audit(
            AuditEvent::new(AuditKind::Lockout, AuditSubject::User(owner.id())),
            client,
        );
        Err(PasskeySignInError::Locked {
            retry_after: self.ports.lockout.policy().lock_duration,
        })
    }

    /// Verifies the assertion and advances the counter and the flags of the credential, which
    /// the store does only while the credential still has the usage the sign-in started from.
    async fn verify_and_record(
        &self,
        presented: &Presented<'_>,
        stored: &PasskeyCredential,
        owner: &User,
    ) -> Result<(), PasskeySignInError> {
        let record = self
            .ports
            .verifier
            .verify_assertion(presented.challenge, &presented.json, &stored.record)
            .map_err(|error| match error {
                PasskeyError::Rejected => {
                    self.failed(AuditSubject::User(owner.id()), presented.client)
                }
                other @ (PasskeyError::BadRequest(_) | PasskeyError::Internal) => {
                    PasskeySignInError::Passkey(other)
                }
            })?;
        let used = stored.clone().used(record, self.ports.clock.now());
        let recorded = self
            .ports
            .credentials
            .record_usage(&used, stored.record.usage())
            .await
            .map_err(PasskeySignInFailure::Credentials)?;
        if recorded {
            Ok(())
        } else {
            Err(self.failed(AuditSubject::User(owner.id()), presented.client))
        }
    }

    /// The challenge is claimed already; removing it is housekeeping, which never fails a sign-in.
    async fn forget(&self, challenge: &PasskeyChallenge) {
        if self.ports.challenges.delete(&challenge.id).await.is_err() {
            cleanup_failed(&challenge.id);
        }
    }

    /// Writes the event of a failed passkey sign-in and answers the 401.
    fn failed(&self, subject: AuditSubject, client: &ClientContext) -> PasskeySignInError {
        self.audit(
            AuditEvent::new(AuditKind::SigninFailure, subject).with_reason(REASON_INVALID_PASSKEY),
            client,
        );
        PasskeySignInError::InvalidCredential
    }

    fn audit(&self, event: AuditEvent, client: &ClientContext) {
        let event = match client.ip_address.parse::<IpAddr>() {
            Ok(address) => event.with_client_ip(address),
            Err(_not_an_address) => event,
        };
        self.audit.record(&event);
    }
}

/// Says that the challenge of a sign-in stayed in its store.
fn cleanup_failed(challenge_id: &str) {
    tracing::warn!(challenge_id, "Passkey sign-in challenge cleanup failed.");
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
