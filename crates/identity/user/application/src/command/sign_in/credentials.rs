//! The credential check of a sign-in (`UserCredentialValidator`).

use std::sync::Arc;

use shared_domain::{
    AuditEvent, AuditKind, AuditLog, AuditSubject, Counter, Metrics, NoMetrics, Uuid,
};
use user_domain::credential::PasswordHasher;
use user_domain::lockout::LockoutStore;
use user_domain::user::{User, UserColumn, UserRepository, normalize_email};

use super::{SignInError, SignInRequest, unknown_subject, with_client};

/// The password the dummy hash belongs to.
pub const DUMMY_PASSWORD: &str = "user-auth-dummy-password";

/// The reason the audit channel gives a failed sign-in.
const REASON_INVALID_CREDENTIALS: &str = "invalid_credentials";

/// What the credential check reads and writes.
#[derive(Debug, Clone)]
pub struct CredentialPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The hasher that verifies passwords.
    pub passwords: Arc<dyn PasswordHasher>,
    /// The counters of failed sign-ins.
    pub lockout: Arc<dyn LockoutStore>,
    /// A hash of [`DUMMY_PASSWORD`] made by the configured hasher at startup. An address without
    /// an account is checked against it, so that it costs as much time as a wrong password of an
    /// existing account at any cost.
    pub dummy_hash: String,
}

/// Decides whether a request holds the credentials of an account.
#[derive(Debug, Clone)]
pub(super) struct Credentials {
    ports: CredentialPorts,
    audit: Arc<dyn AuditLog>,
    metrics: Arc<dyn Metrics>,
}

impl Credentials {
    pub(super) fn new(ports: CredentialPorts, audit: Arc<dyn AuditLog>) -> Self {
        Self {
            ports,
            audit,
            metrics: Arc::new(NoMetrics),
        }
    }

    pub(super) fn with_metrics(mut self, metrics: Arc<dyn Metrics>) -> Self {
        self.metrics = metrics;
        self
    }

    /// The account whose address and password the request holds.
    ///
    /// A locked account is refused before the password is looked at, and again after the
    /// verification when a parallel request locked it meanwhile, whatever the password was. A wrong password or an
    /// unknown address counts as a failure and ends in 401, or in 423 when it is the failure that
    /// locks the account. A correct password forgets the failures and replaces a hash that is not
    /// in the current form.
    pub(super) async fn authenticate(&self, request: &SignInRequest) -> Result<User, SignInError> {
        let email = normalize_email(&request.email);
        if self.ports.lockout.is_locked(&email).await? {
            return Err(self.locked(&email, None, request));
        }
        let found = self.find(&email).await?;
        let verdict = self.verify(found, &request.password).await?;
        self.settle(&email, verdict, request).await
    }

    /// Ends the check once the password is verified. The lock is read again here, because the
    /// first read ran before the slow verification and a parallel burst may have locked the
    /// account meanwhile: then the answer is the same 423 whatever the password was, and the lock
    /// is neither cleared nor extended.
    async fn settle(
        &self,
        email: &str,
        verdict: Verdict,
        request: &SignInRequest,
    ) -> Result<User, SignInError> {
        if self.ports.lockout.is_locked(email).await? {
            return Err(self.locked(email, None, request));
        }
        match verdict {
            Verdict::Accepted(user) => {
                let user = self.rehashed(*user, &request.password).await?;
                self.ports.lockout.clear(email).await?;
                Ok(user)
            }
            Verdict::Rejected(account) => Err(self.failed(email, account, request).await?),
        }
    }

    /// The only account of the address; two accounts that differ in case only count as none, as
    /// in PHP.
    async fn find(&self, email: &str) -> Result<Option<User>, SignInError> {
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

    /// Checks `password` against the account; without an account it is checked against the dummy
    /// hash, which costs the same time, and never matches.
    async fn verify(&self, found: Option<User>, password: &str) -> Result<Verdict, SignInError> {
        let Some(user) = found else {
            self.ports
                .passwords
                .verify(&self.ports.dummy_hash, password)
                .await?;
            return Ok(Verdict::Rejected(None));
        };
        if self
            .ports
            .passwords
            .verify(user.password_hash(), password)
            .await?
        {
            Ok(Verdict::Accepted(Box::new(user)))
        } else {
            Ok(Verdict::Rejected(Some(user.id())))
        }
    }

    async fn rehashed(&self, mut user: User, password: &str) -> Result<User, SignInError> {
        if self.ports.passwords.needs_rehash(user.password_hash()) {
            let replaced = user.password_hash().to_owned();
            user.upgrade_password_hash(self.ports.passwords.hash(password).await?);
            self.ports
                .users
                .update_column(
                    &user,
                    UserColumn::PasswordHash {
                        replacing: &replaced,
                    },
                )
                .await?;
        }
        Ok(user)
    }

    /// Counts a failure and says which answer it earns.
    async fn failed(
        &self,
        email: &str,
        account: Option<Uuid>,
        request: &SignInRequest,
    ) -> Result<SignInError, SignInError> {
        let locked = self.ports.lockout.record_failure(email).await?;
        self.audit.record(&with_client(
            AuditEvent::new(AuditKind::SigninFailure, subject(email, account))
                .with_reason(REASON_INVALID_CREDENTIALS),
            request,
        ));
        if locked {
            self.metrics.increment(Counter::AccountLockouts, &[]);
            return Ok(self.locked(email, account, request));
        }
        Ok(SignInError::InvalidCredentials)
    }

    fn locked(&self, email: &str, account: Option<Uuid>, request: &SignInRequest) -> SignInError {
        self.audit.record(&with_client(
            AuditEvent::new(AuditKind::Lockout, subject(email, account)),
            request,
        ));
        SignInError::Locked {
            retry_after: self.ports.lockout.policy().lock_duration,
        }
    }
}

/// What the check of a password found.
enum Verdict {
    /// The password belongs to the account.
    Accepted(Box<User>),
    /// It does not; the identifier of the account, when there is one.
    Rejected(Option<Uuid>),
}

fn subject(email: &str, account: Option<Uuid>) -> AuditSubject {
    account.map_or_else(|| unknown_subject(email), AuditSubject::User)
}
