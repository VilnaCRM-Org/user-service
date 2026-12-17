//! Adds a passkey to the account of a signed-in user (`StartPasskeyRegistrationCommandHandler`
//! and `CompletePasskeyRegistrationCommandHandler` of the PHP service).
//!
//! `start` makes the WebAuthn creation options for the account, excluding the credentials it has
//! already, and stores them as a challenge of the purpose `registration` that remembers the
//! account. `complete` claims that challenge once, only for the account it was issued to,
//! verifies the attestation, stores the credential (a credential id that is stored already is a
//! conflict) and removes the challenge, which is best effort once the credential is stored.
//!
//! The PHP service asks for no recent sign-in, no second factor and no limit on the number of
//! credentials, and writes no event or audit entry for a registration; neither does this one.

pub mod error;

use std::sync::Arc;

use serde_json::Value;
use user_domain::access_token::Principal;
use user_domain::passkey::{
    ChallengeContext, PasskeyChallenge, PasskeyChallengeStore, PasskeyCredential,
    PasskeyCredentialStore, PasskeyPurpose, PasskeyRecord, PasskeyStoreError, PasskeyVerifier,
};
use user_domain::user::{User, UserRepository, normalize_email};

use crate::query::get_user::access::user_role;
pub use error::{PasskeyRegistrationError, PasskeyRegistrationFailure};
use shared_domain::{Clock, UuidGenerator};

/// What a signed-in user sends to finish a registration.
#[derive(Clone, PartialEq, Eq)]
pub struct CompletePasskeyRegistration {
    /// The identifier of the challenge of the first step.
    pub challenge_id: String,
    /// The credential the authenticator made, as the browser produced it.
    pub credential: Value,
    /// The name of the credential; blank means the default.
    pub label: String,
}

impl std::fmt::Debug for CompletePasskeyRegistration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompletePasskeyRegistration")
            .field("challenge_id", &self.challenge_id)
            .finish_non_exhaustive()
    }
}

/// What the client needs to create the credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedPasskeyRegistration {
    /// The identifier of the challenge, which the client sends back.
    pub challenge_id: String,
    /// The `publicKey` creation options.
    pub public_key: Value,
}

/// What the use case reads and writes.
#[derive(Debug, Clone)]
pub struct PasskeyRegistrationPorts {
    /// The users, to find the account of the token.
    pub users: Arc<dyn UserRepository>,
    /// The challenges of the ceremonies.
    pub challenges: Arc<dyn PasskeyChallengeStore>,
    /// The credentials of the users.
    pub credentials: Arc<dyn PasskeyCredentialStore>,
    /// Makes the options and verifies the attestation.
    pub verifier: Arc<dyn PasskeyVerifier>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the challenge and the credential.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Adds passkeys to the accounts of signed-in users.
#[derive(Debug, Clone)]
pub struct PasskeyRegistrationHandler {
    ports: PasskeyRegistrationPorts,
}

impl PasskeyRegistrationHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: PasskeyRegistrationPorts) -> Self {
        Self { ports }
    }

    /// Starts a registration for `caller`: stores a challenge and answers the creation options.
    ///
    /// # Errors
    ///
    /// [`PasskeyRegistrationError::Forbidden`] for a caller without `ROLE_USER`,
    /// [`PasskeyRegistrationError::Unauthenticated`] when the token names no account,
    /// [`PasskeyRegistrationError::Passkey`] when the options cannot be built and
    /// [`PasskeyRegistrationError::Failed`] when a store fails.
    pub async fn start(
        &self,
        caller: Option<&Principal>,
    ) -> Result<StartedPasskeyRegistration, PasskeyRegistrationError> {
        let user = self.authenticated(caller).await?;
        let user_id = user.id().to_string();
        let email = normalize_email(user.email());
        let display_name = user.initials();
        let existing: Vec<PasskeyRecord> = self
            .ports
            .credentials
            .find_by_user_id(&user_id)
            .await?
            .into_iter()
            .map(|credential| credential.record)
            .collect();
        let ceremony =
            self.ports
                .verifier
                .start_registration(&email, &user_id, display_name, &existing)?;
        let public_key = serde_json::from_str::<Value>(&ceremony.options)
            .map_err(|error| PasskeyRegistrationFailure::Options(error.to_string()))?;
        let challenge = PasskeyChallenge::issue(
            self.ports.ids.generate().to_string(),
            PasskeyPurpose::Registration,
            ceremony,
            self.ports.clock.now(),
            self.ports.verifier.challenge_ttl(),
        )
        .with_context(ChallengeContext {
            email: Some(email),
            initials: None,
            display_name: Some(display_name.to_owned()),
            user_id: Some(user_id),
            remember_me: false,
        });
        self.ports.challenges.save(&challenge).await?;
        Ok(StartedPasskeyRegistration {
            challenge_id: challenge.id,
            public_key,
        })
    }

    /// Completes a registration for `caller`: verifies the attestation and stores the
    /// credential; answers its credential id.
    ///
    /// The challenge is claimed first and for good: whatever fails after that, the client starts
    /// over with new options.
    ///
    /// # Errors
    ///
    /// [`PasskeyRegistrationError::Forbidden`] for a caller without `ROLE_USER`,
    /// [`PasskeyRegistrationError::Unauthenticated`] for a token without a subject,
    /// [`PasskeyRegistrationError::InvalidChallenge`] for a challenge that is unknown, claimed,
    /// expired, of another purpose or issued to another user,
    /// [`PasskeyRegistrationError::Passkey`] for a credential that is not valid,
    /// [`PasskeyRegistrationError::CredentialTaken`] when the credential is stored already and
    /// [`PasskeyRegistrationError::Failed`] when a store fails.
    pub async fn complete(
        &self,
        caller: Option<&Principal>,
        request: &CompletePasskeyRegistration,
    ) -> Result<String, PasskeyRegistrationError> {
        let user_id = Self::subject_of(caller)?;
        let now = self.ports.clock.now();
        let challenge = self
            .ports
            .challenges
            .claim_active_for_user(
                &request.challenge_id,
                PasskeyPurpose::Registration,
                user_id,
                now,
            )
            .await?
            .ok_or(PasskeyRegistrationError::InvalidChallenge)?;
        let record = self
            .ports
            .verifier
            .verify_attestation(&challenge, &request.credential.to_string())?;
        let credential = PasskeyCredential::register(
            self.ports.ids.generate().to_string(),
            user_id.to_owned(),
            record,
            &request.label,
            now,
        );
        self.store(&credential).await?;
        self.forget(&challenge).await;
        Ok(credential.record.credential_id)
    }

    /// The user id of the token of `caller`.
    fn subject_of(caller: Option<&Principal>) -> Result<&str, PasskeyRegistrationError> {
        let subject = user_role(caller)
            .ok_or(PasskeyRegistrationError::Forbidden)?
            .subject();
        if subject.is_empty() {
            Err(PasskeyRegistrationError::Unauthenticated)
        } else {
            Ok(subject)
        }
    }

    /// Stores `credential`; a credential id that is stored already is a conflict.
    async fn store(&self, credential: &PasskeyCredential) -> Result<(), PasskeyRegistrationError> {
        if self.ports.credentials.save(credential).await? {
            Ok(())
        } else {
            Err(PasskeyRegistrationError::CredentialTaken)
        }
    }

    /// Removes the challenge once it is used; the credential is stored, so a failure is only
    /// logged.
    async fn forget(&self, challenge: &PasskeyChallenge) {
        if let Err(error) = self.ports.challenges.delete(&challenge.id).await {
            report_unremoved(error, &challenge.id);
        }
    }

    /// The account of `caller`.
    async fn authenticated(
        &self,
        caller: Option<&Principal>,
    ) -> Result<User, PasskeyRegistrationError> {
        let principal = user_role(caller).ok_or(PasskeyRegistrationError::Forbidden)?;
        self.ports
            .users
            .find_by_id(principal.subject())
            .await?
            .ok_or(PasskeyRegistrationError::Unauthenticated)
    }
}

/// Logs the challenge that could not be removed.
fn report_unremoved(error: PasskeyStoreError, challenge_id: &str) {
    tracing::warn!(%error, challenge_id, "the passkey registration challenge could not be removed");
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
