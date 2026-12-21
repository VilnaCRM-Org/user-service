//! The credential check of a sign-in (`UserCredentialValidator`).

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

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

/// The clock and the sleep of the timing floor, which a test replaces.
#[async_trait::async_trait]
pub trait Delay: std::fmt::Debug + Send + Sync {
    /// A monotonic instant.
    fn now(&self) -> Instant;

    /// Waits `duration` without holding a thread.
    async fn sleep(&self, duration: Duration);
}

/// The [`Delay`] of the process: the monotonic clock and the timer of the runtime.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioDelay;

#[async_trait::async_trait]
impl Delay for TokioDelay {
    fn now(&self) -> Instant {
        Instant::now()
    }

    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }
}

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
    /// The least time a refused sign-in takes while hashes of the PHP service may be left
    /// (security finding SEC-25): about the time of one bcrypt check at their highest cost. A
    /// refusal that did not check a bcrypt hash itself waits out the rest of it, so the time of a
    /// refusal does not tell an account with a bcrypt hash from one without. The wait holds no
    /// permit of the hashing queue and uses no CPU. `None` when the operator has switched it off
    /// because no bcrypt hash is left.
    pub timing_floor: Option<Duration>,
    /// Tells the time and waits.
    pub delay: Arc<dyn Delay>,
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
        let network = request.client.ip_address.as_str();
        if self.ports.lockout.is_locked(&email, network).await? {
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
        let network = request.client.ip_address.as_str();
        if self.ports.lockout.is_locked(email, network).await? {
            return Err(self.locked(email, None, request));
        }
        match verdict {
            Verdict::Accepted(user) => {
                let user = self.rehashed(*user, &request.password).await?;
                self.ports.lockout.clear(email, network).await?;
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

    /// Checks `password` against the account. A password that is refused ends with what the
    /// check of the account did not spend (see [`Self::pad`]), so that the time of a refusal is
    /// the same for an address without an account and for an account of any hash.
    async fn verify(&self, found: Option<User>, password: &str) -> Result<Verdict, SignInError> {
        let started = self.ports.delay.now();
        let Some(user) = found else {
            self.pad(Pad::Both, started, password).await?;
            return Ok(Verdict::Rejected(None));
        };
        let legacy = is_bcrypt(user.password_hash());
        if self
            .ports
            .passwords
            .verify(user.password_hash(), password)
            .await?
        {
            return Ok(Verdict::Accepted(Box::new(user)));
        }
        let pad = if legacy { Pad::Modern } else { Pad::Wait };
        self.pad(pad, started, password).await?;
        Ok(Verdict::Rejected(Some(user.id())))
    }

    /// Spends what `pad` says: the Argon2id dummy check, which goes through the bounded queue of
    /// the hasher, and the wait for the timing floor, which starts at `started`.
    async fn pad(&self, pad: Pad, started: Instant, password: &str) -> Result<(), SignInError> {
        if pad != Pad::Wait {
            self.ports
                .passwords
                .verify(&self.ports.dummy_hash, password)
                .await?;
        }
        if pad != Pad::Modern {
            self.wait_out_floor(started).await;
        }
        Ok(())
    }

    /// Waits until `started` is the timing floor ago. It runs after the hashing, so it holds no
    /// permit and uses no CPU.
    async fn wait_out_floor(&self, started: Instant) {
        let Some(floor) = self.ports.timing_floor else {
            return;
        };
        let spent = self.ports.delay.now().saturating_duration_since(started);
        let rest = floor.saturating_sub(spent);
        if !rest.is_zero() {
            self.ports.delay.sleep(rest).await;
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
        let locked = self
            .ports
            .lockout
            .record_failure(email, &request.client.ip_address)
            .await?;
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

/// What follows a refused password: what the check of the account spent already decides it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pad {
    /// The Argon2id dummy check only: the account held a bcrypt hash, which took its time.
    Modern,
    /// The wait for the timing floor only: the account held an Argon2id hash.
    Wait,
    /// The dummy check and the wait: there was no account.
    Both,
}

/// Whether `hash` is a bcrypt hash of the PHP service.
fn is_bcrypt(hash: &str) -> bool {
    hash.starts_with("$2")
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
