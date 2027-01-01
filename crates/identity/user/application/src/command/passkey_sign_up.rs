//! Signs a visitor up with a passkey (`StartPasskeySignUpCommandHandler`,
//! `CompletePasskeySignUpCommandHandler`, `PasskeySignUpIssuer` and `PasskeyUserFactory` of the
//! PHP service).
//!
//! The sign-up has two steps. `start` checks that the address is free, makes the WebAuthn
//! creation options for a user id that is picked now, and stores them as a challenge of the
//! purpose `signup` that remembers the address, the initials, the display name and the user id.
//! `complete` claims the challenge once, verifies the attestation and, in one transaction, stores
//! the account without a password (the stored password is a random one nobody knows), its
//! confirmation token and mail, the credential, the session with its first refresh token, and
//! removes the challenge. Like `signInUser` it hands tokens back, which a command may not do, so
//! it is a use case that the REST and the GraphQL adapter call, not a command on the bus.

pub mod error;

use std::sync::Arc;

use crate::audit;
use serde_json::{Value, json};
use shared_application::outbox::user_event_message;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Counter, Locale,
    Metrics, Uuid, UuidGenerator,
};
use user_domain::confirmation::{ConfirmationToken, Registration, TOKEN_BYTES};
use user_domain::credential::{PasswordHasher, TokenGenerator, TokenHash};
use user_domain::passkey::{
    ChallengeContext, PasskeyChallenge, PasskeyChallengeStore, PasskeyCredential, PasskeyPurpose,
    PasskeySignUp, PasskeySignUpStore, PasskeyVerifier,
};
use user_domain::session::ClientContext;
use user_domain::user::{EventContext, Initials, User, UserRepository, normalize_email};

use super::create_user::mail;
use super::sign_in::session::{IssuedTokens, SessionIssuer, SessionPorts, SessionSettings};
pub use error::{PasskeySignUpError, PasskeySignUpFailure};

/// The number of random bytes of the password nobody knows (`bin2hex(random_bytes(32))`).
const RANDOM_PASSWORD_BYTES: usize = 32;

/// What a visitor asks for to start a sign-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartPasskeySignUp {
    /// The e-mail address as the client wrote it.
    pub email: String,
    /// The initials.
    pub initials: String,
    /// The name the authenticator shows; blank means the initials.
    pub display_name: String,
}

/// What the client needs to create the credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedPasskeySignUp {
    /// The identifier of the challenge, which the client sends back.
    pub challenge_id: String,
    /// The `publicKey` creation options.
    pub public_key: Value,
}

/// What a client sends to finish a sign-up.
#[derive(Clone, PartialEq, Eq)]
pub struct CompletePasskeySignUp {
    /// The identifier of the challenge of the first step.
    pub challenge_id: String,
    /// The credential the authenticator made, as the browser produced it.
    pub credential: Value,
    /// The name of the credential; blank means the default.
    pub label: String,
    /// Whether the client asks to stay signed in.
    pub remember_me: bool,
    /// The address and the user agent of the client.
    pub client: ClientContext,
    /// The language of the request, which the confirmation mail and its link are in.
    pub locale: Locale,
}

impl std::fmt::Debug for CompletePasskeySignUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompletePasskeySignUp")
            .field("challenge_id", &self.challenge_id)
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// What the use case reads and writes.
#[derive(Debug, Clone)]
pub struct PasskeySignUpPorts {
    /// The users, to see that the address is free.
    pub users: Arc<dyn UserRepository>,
    /// The challenges of the ceremonies.
    pub challenges: Arc<dyn PasskeyChallengeStore>,
    /// Makes the options and verifies the attestation.
    pub verifier: Arc<dyn PasskeyVerifier>,
    /// Stores the sign-up.
    pub store: Arc<dyn PasskeySignUpStore>,
    /// Hashes the password nobody knows.
    pub hasher: Arc<dyn PasswordHasher>,
    /// Generates the confirmation token and the password nobody knows.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Digests the confirmation token.
    pub token_hash: Arc<dyn TokenHash>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the user, the challenge, the credential and the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// Where `user_service_users_registered_total` is counted.
    pub metrics: Arc<dyn Metrics>,
}

/// Settings of the use case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeySignUpSettings {
    /// The origin the links of the mail are built on.
    pub frontend_base_url: String,
    /// The topic of the events of the users.
    pub events_topic: String,
}

/// Signs visitors up with a passkey.
#[derive(Debug, Clone)]
pub struct PasskeySignUpHandler {
    ports: PasskeySignUpPorts,
    sessions: SessionIssuer,
    settings: PasskeySignUpSettings,
    audit: Arc<dyn AuditLog>,
}

impl PasskeySignUpHandler {
    /// The handler over `ports`, opening sessions through `sessions` with the lifetimes of
    /// `session_settings` and writing its events to `audit`.
    #[must_use]
    pub fn new(
        ports: PasskeySignUpPorts,
        sessions: SessionPorts,
        session_settings: SessionSettings,
        settings: PasskeySignUpSettings,
        audit: Arc<dyn AuditLog>,
    ) -> Self {
        Self {
            ports,
            sessions: SessionIssuer::new(sessions, session_settings),
            settings,
            audit,
        }
    }

    /// Starts a sign-up: stores a challenge and answers the creation options.
    ///
    /// # Errors
    ///
    /// [`PasskeySignUpError::EmailTaken`] when an account owns the address and
    /// [`PasskeySignUpError::Failed`] or [`PasskeySignUpError::Passkey`] when a store or the
    /// verifier fails.
    pub async fn start(
        &self,
        request: &StartPasskeySignUp,
    ) -> Result<StartedPasskeySignUp, PasskeySignUpError> {
        let email = normalize_email(&request.email);
        self.ensure_free(&email).await?;
        let display_name = display_name(&request.display_name, &request.initials);
        let user_id = self.ports.ids.generate().to_string();
        let ceremony =
            self.ports
                .verifier
                .start_registration(&email, &user_id, display_name, &[])?;
        let public_key = serde_json::from_str::<Value>(&ceremony.options)
            .map_err(|error| PasskeySignUpFailure::Options(error.to_string()))?;
        let challenge = PasskeyChallenge::issue(
            self.ports.ids.generate().to_string(),
            PasskeyPurpose::SignUp,
            ceremony,
            self.ports.clock.now(),
            self.ports.verifier.challenge_ttl(),
        )
        .with_context(ChallengeContext {
            email: Some(email),
            initials: Some(request.initials.clone()),
            display_name: Some(display_name.to_owned()),
            user_id: Some(user_id),
            remember_me: false,
        });
        self.ports
            .challenges
            .save(&challenge)
            .await
            .map_err(PasskeySignUpFailure::Challenges)?;
        Ok(StartedPasskeySignUp {
            challenge_id: challenge.id,
            public_key,
        })
    }

    /// Completes a sign-up: verifies the attestation, stores the account, the credential and the
    /// session in one transaction, and answers the tokens.
    ///
    /// The challenge is claimed first and for good: whatever fails after that, the client starts
    /// over with new options.
    ///
    /// # Errors
    ///
    /// [`PasskeySignUpError::InvalidChallenge`] for a challenge that is unknown, claimed, expired
    /// or not of a sign-up, [`PasskeySignUpError::EmailTaken`] and
    /// [`PasskeySignUpError::CredentialTaken`] for a conflict, [`PasskeySignUpError::Passkey`]
    /// for a credential that is not valid and [`PasskeySignUpError::Failed`] when a dependency
    /// fails. Nothing is stored for any of them.
    pub async fn complete(
        &self,
        request: &CompletePasskeySignUp,
    ) -> Result<IssuedTokens, PasskeySignUpError> {
        let now = self.ports.clock.now();
        let challenge = self
            .ports
            .challenges
            .claim_active(&request.challenge_id, PasskeyPurpose::SignUp, now)
            .await
            .map_err(PasskeySignUpFailure::Challenges)?
            .ok_or(PasskeySignUpError::InvalidChallenge)?;
        let (email, initials, user_id) = signup_context(&challenge)?;
        self.ensure_free(&email).await?;
        let record = self
            .ports
            .verifier
            .verify_attestation(&challenge, &request.credential.to_string())?;
        let credential = PasskeyCredential::register(
            self.ports.ids.generate().to_string(),
            user_id.to_string(),
            record,
            &request.label,
            now,
        );
        let user = self.new_user(user_id, &email, &initials).await?;
        let prepared = self
            .sessions
            .prepare(&user, request.remember_me, &request.client)
            .map_err(PasskeySignUpFailure::Signing)?;
        let registration = self.registration(user, &email, request.locale, now)?;
        self.ports
            .store
            .complete(&PasskeySignUp {
                registration,
                credential,
                challenge_id: challenge.id,
                session: prepared.session,
                refresh_token: prepared.refresh_token,
            })
            .await?;
        self.ports.metrics.increment(Counter::UsersRegistered, &[]);
        self.audit_signed_in(user_id, prepared.session_id, &request.client);
        Ok(prepared.tokens)
    }

    async fn ensure_free(&self, email: &str) -> Result<(), PasskeySignUpError> {
        let owners = self
            .ports
            .users
            .find_by_email_case_insensitive(email)
            .await
            .map_err(PasskeySignUpFailure::Users)?;
        if owners.is_empty() {
            Ok(())
        } else {
            Err(PasskeySignUpError::EmailTaken)
        }
    }

    /// The account the sign-up creates: unconfirmed, with a hash of a random password that
    /// nobody knows, marked as such.
    async fn new_user(
        &self,
        user_id: Uuid,
        email: &str,
        initials: &Initials,
    ) -> Result<User, PasskeySignUpFailure> {
        let hash = self
            .ports
            .hasher
            .hash(&self.ports.tokens.generate(RANDOM_PASSWORD_BYTES))
            .await
            .map_err(PasskeySignUpFailure::Hashing)?;
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: self.ports.clock.now(),
        };
        let mut user = User::register(user_id, email, initials, hash, context);
        user.mark_password_unknown();
        Ok(user)
    }

    /// What the account stores with it: the token of its confirmation mail, the mail and the
    /// envelope of `UserRegistered`, as a password registration writes them.
    fn registration(
        &self,
        mut user: User,
        email: &str,
        locale: Locale,
        now: std::time::SystemTime,
    ) -> Result<Registration, PasskeySignUpFailure> {
        let outbox = self.outbox(&mut user)?;
        let secret = self.ports.tokens.generate(TOKEN_BYTES);
        let digest = self.ports.token_hash.digest(&secret);
        let link = mail::confirmation_link(&self.settings.frontend_base_url, &secret, locale);
        let event_id = self.ports.ids.generate();
        Ok(Registration {
            token: ConfirmationToken::issue(digest.clone(), user.id(), email.to_owned(), now),
            mails: vec![mail::confirmation_intent(event_id, email, link, digest)],
            outbox,
            user,
            consent: None,
        })
    }

    /// The envelopes of the events of `user`: the id of the user and the event name, never the
    /// address.
    fn outbox(&self, user: &mut User) -> Result<Vec<OutboxMessage>, PasskeySignUpFailure> {
        user.pull_domain_events()
            .iter()
            .map(|event| {
                let data = json!({ "userId": event.aggregate_id().to_string() });
                user_event_message(&self.settings.events_topic, event.as_ref(), &data)
                    .map_err(PasskeySignUpFailure::Event)
            })
            .collect()
    }

    fn audit_signed_in(&self, user_id: Uuid, session_id: Uuid, client: &ClientContext) {
        let event = AuditEvent::new(AuditKind::SigninSuccess, AuditSubject::User(user_id))
            .with_session(session_id);
        self.audit
            .record(&audit::from_address(event, &client.ip_address));
    }
}

/// The name the authenticator shows: the trimmed display name, else the initials.
fn display_name<'a>(display_name: &'a str, initials: &'a str) -> &'a str {
    let trimmed = display_name.trim();
    if trimmed.is_empty() {
        initials
    } else {
        trimmed
    }
}

/// The address, the initials and the user id that a sign-up challenge remembers; a challenge that
/// lacks one of them, or whose text is not valid, is as good as none.
fn signup_context(
    challenge: &PasskeyChallenge,
) -> Result<(String, Initials, Uuid), PasskeySignUpError> {
    let context = &challenge.context;
    let (Some(email), Some(initials), Some(user_id)) =
        (&context.email, &context.initials, &context.user_id)
    else {
        return Err(PasskeySignUpError::InvalidChallenge);
    };
    let initials =
        Initials::parse(initials).map_err(|_invalid| PasskeySignUpError::InvalidChallenge)?;
    let user_id = Uuid::parse(user_id).map_err(|_invalid| PasskeySignUpError::InvalidChallenge)?;
    Ok((email.clone(), initials, user_id))
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
