//! A token request that overlaps the deletion of an account, over PostgreSQL: the request is held
//! after it claimed its credential and before it stores its tokens, the deletion runs up to its
//! commit, and then both go on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use oauth_domain::repository::{AccessTokenRepository, OAuthStoreError};
use oauth_domain::token::{AccessToken, TokenId};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use service::oauth_deletion::OAuthCredentialsCleanup;
use service::oauth_revocation::{OAuthCredentialsReset, account_revocation};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{BoxError, Clock, Uuid};
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::UnitOfWork;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use tokio::sync::Notify;
use user_domain::deletion::{
    AccountRemoval, AccountRemover as _, DeletionTransaction, UserDeletionCleanup,
};
use user_domain::email_change::{
    Applied, Claim, EmailChangeRequest, EmailChangeStore as _, EmailChangeWrite, RequestKind,
    RequestedChange, Writes,
};
use user_domain::password_reset::{
    CredentialResetHook, PasswordResetConfirmation, PasswordResetConfirmer as _,
    PasswordResetToken, ResetTransaction,
};
use user_domain::profile::{OtherSessions, ProfileChange, ProfileStore as _};
use user_domain::session::{RevocationReason, SessionSignOut as _};
use user_domain::user::{EventContext, User};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::email_change_requests::replace_on;
use user_infrastructure::persistence::password_reset_tokens::insert;
use user_infrastructure::persistence::{
    PgAccountRemover, PgEmailChangeRequests, PgPasswordResetConfirmer, PgProfileStore,
    PgSessionSignOut, PgUserRepository,
};

use crate::support::no_mail_limit;

/// Holds the first access token that the grant issues until the test lets it go, so that the
/// presented credential is spent and the new pair is not stored yet.
#[derive(Debug)]
pub(crate) struct HeldIssuance {
    pub(crate) inner: Arc<PgAccessTokenRepository>,
    pub(crate) held: Arc<Gate>,
}

#[async_trait::async_trait]
impl AccessTokenRepository for HeldIssuance {
    async fn find(&self, id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError> {
        self.inner.find(id).await
    }

    async fn save(&self, token: &AccessToken) -> Result<(), OAuthStoreError> {
        self.held.pass().await;
        self.inner.save(token).await
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.inner.clear_expired().await
    }
}

/// A step that waits for the test once it is armed: it says that it was reached and goes on when
/// it is released. Unarmed, or a second time, it lets everything pass.
#[derive(Debug, Default)]
pub(crate) struct Gate {
    armed: AtomicBool,
    pub(crate) reached: Notify,
    pub(crate) released: Notify,
}

impl Gate {
    pub(crate) fn arm(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }

    async fn pass(&self) {
        if self.armed.swap(false, Ordering::SeqCst) {
            self.reached.notify_one();
            self.released.notified().await;
        }
    }
}

/// The last cleanup of a deletion: every credential is revoked and nothing is committed yet.
#[derive(Debug)]
struct HeldCommit(Arc<Gate>);

#[async_trait::async_trait]
impl UserDeletionCleanup for HeldCommit {
    async fn cleanup(
        &self,
        _transaction: &mut dyn DeletionTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        self.0.pass().await;
        Ok(())
    }
}

/// A deletion that has revoked every credential and not committed yet.
pub(crate) struct HeldDeletion {
    committing: Arc<Gate>,
    deleting: tokio::task::JoinHandle<bool>,
}

impl HeldDeletion {
    /// Starts to remove the account of `owner` and returns once only the commit is left.
    pub(crate) async fn start(pool: &PgPool, owner: User) -> Self {
        let committing = Arc::new(Gate::default());
        committing.arm();
        let remover = PgAccountRemover::uncached(pool.clone());
        let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![
            Arc::new(OAuthCredentialsCleanup),
            Arc::new(HeldCommit(Arc::clone(&committing))),
        ];
        let removal = AccountRemoval {
            user: owner,
            revoked_at: SystemTime::UNIX_EPOCH,
            outbox: Vec::new(),
        };
        let deleting =
            tokio::spawn(async move { remover.remove(&removal, &cleanups).await.is_ok() });
        committing.reached.notified().await;
        Self {
            committing,
            deleting,
        }
    }

    /// Lets the deletion commit and waits for it.
    pub(crate) async fn commit(self) {
        self.committing.released.notify_one();
        assert!(self.deleting.await.unwrap(), "the deletion failed");
    }
}

/// Waits until the request has answered or waits for a lock of this database.
pub(crate) async fn answered_or_blocked<T>(pool: &PgPool, task: &tokio::task::JoinHandle<T>) {
    for _ in 0..400 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting > 0 || task.is_finished() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the request neither answered nor waited within 10 seconds");
}

/// A change of the account that ends every OAuth credential of it and keeps the account.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Ending {
    SignOutAll,
    PasswordChange,
    PasswordReset,
    EmailChange,
}

impl Ending {
    /// Makes the change for `owner` through the store that serves it, to its commit.
    pub(crate) async fn apply(self, pool: &PgPool, owner: &User) {
        match self {
            Self::SignOutAll => sign_out_all(pool, owner).await,
            Self::PasswordChange => change_password(pool, owner).await,
            Self::PasswordReset => reset_password(pool, owner, Vec::new()).await,
            Self::EmailChange => confirm_email_change(pool, owner).await,
        }
    }
}

async fn sign_out_all(pool: &PgPool, owner: &User) {
    PgSessionSignOut::new(pool.clone())
        .with_credentials_revocation(account_revocation())
        .sign_out_all(
            &owner.id().to_string(),
            instant(),
            RevocationReason::UserInitiated,
            &|_| Ok(Vec::new()),
        )
        .await
        .unwrap();
}

pub(crate) fn profile_store(pool: &PgPool) -> PgProfileStore {
    PgProfileStore::new(
        pool.clone(),
        cache(pool),
        mail_outbox(),
        clock(),
        no_mail_limit(),
    )
    .with_credentials_revocation(account_revocation())
}

async fn change_password(pool: &PgPool, owner: &User) {
    let mut changed = User::restore(owner.record().clone());
    changed.set_password_hash("$2y$12$changed".to_owned());
    profile_store(pool)
        .store(
            &ProfileChange {
                checked: None,
                user: &changed,
                revoke_others: Some(OtherSessions {
                    keep_session_id: None,
                    at: instant(),
                }),
                email_change: EmailChangeWrite::Withdraw,
            },
            &|_| Ok(Vec::new()),
        )
        .await
        .unwrap();
}

/// Asks for another address for `owner` and confirms it with the token of the request.
async fn confirm_email_change(pool: &PgPool, owner: &User) {
    let token = format!("{:f>64}", owner.id().to_string().replace('-', ""));
    sqlx::query("UPDATE users SET email_change_seq = 1, pending_email = $2 WHERE id = $1")
        .bind(owner.id().as_uuid())
        .bind(format!("new-{}", owner.email()))
        .execute(pool)
        .await
        .unwrap();
    let request = EmailChangeRequest {
        sequence: 1,
        ..EmailChangeRequest::issue(
            RequestedChange {
                confirmation_token_hash: token.clone(),
                cancellation_token_hash: token.replace('f', "e"),
                user_id: owner.id(),
                old_email: owner.email().to_owned(),
                new_email: format!("new-{}", owner.email()),
            },
            instant(),
        )
    };
    let mut connection = pool.acquire().await.unwrap();
    assert!(replace_on(&mut connection, &request).await.unwrap());
    drop(connection);
    PgEmailChangeRequests::new(pool.clone(), mail_outbox(), cache(pool))
        .with_credentials_revocation(account_revocation())
        .settle(
            &Claim {
                kind: RequestKind::Confirm,
                token_hash: &token,
                now: instant(),
                context: EventContext {
                    event_id: owner.id(),
                    occurred_at: instant(),
                },
            },
            &|_: Applied<'_>| Ok(Writes::default()),
        )
        .await
        .unwrap();
}

/// Confirms a password reset; `then` runs in its transaction after the OAuth revocation.
pub(crate) async fn reset_password(
    pool: &PgPool,
    owner: &User,
    then: Vec<Arc<dyn CredentialResetHook>>,
) {
    // The hash is unique for each account.
    let hash = format!("{:0>64}", owner.id().to_string().replace('-', ""));
    let mut work = UnitOfWork::begin(pool).await.unwrap();
    insert(
        work.connection(),
        &PasswordResetToken::issue(hash.clone(), owner.id(), instant(), Duration::from_hours(1)),
    )
    .await
    .unwrap();
    work.commit().await.unwrap();
    let mut changed = User::restore(owner.record().clone());
    changed.set_password_hash("$2y$12$reset".to_owned());
    let mut hooks: Vec<Arc<dyn CredentialResetHook>> = vec![Arc::new(OAuthCredentialsReset)];
    hooks.extend(then);
    let message = OutboxMessage {
        id: Uuid::parse("00000000-0000-4000-8000-0000000000aa").unwrap(),
        topic: "user.events.v1".to_owned(),
        key: owner.id().to_string(),
        event_type: "user.updated".to_owned(),
        payload: "{}".to_owned(),
        occurred_at: instant(),
    };
    PgPasswordResetConfirmer::new(pool.clone(), mail_outbox(), cache(pool))
        .confirm(
            &PasswordResetConfirmation {
                token_hash: hash,
                user: changed,
                now: instant(),
                revocation: Arc::new(move |_| Ok(message.clone())),
                outbox: Vec::new(),
                mails: Vec::new(),
            },
            &hooks,
        )
        .await
        .unwrap();
}

#[async_trait::async_trait]
impl CredentialResetHook for HeldCommit {
    async fn reset(
        &self,
        _transaction: &mut dyn ResetTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        self.0.pass().await;
        Ok(())
    }
}

/// A password reset that has revoked every OAuth credential and not committed yet.
pub(crate) struct HeldReset {
    committing: Arc<Gate>,
    resetting: tokio::task::JoinHandle<()>,
}

impl HeldReset {
    pub(crate) async fn start(pool: &PgPool, owner: User) -> Self {
        let committing = Arc::new(Gate::default());
        committing.arm();
        let held: Arc<dyn CredentialResetHook> = Arc::new(HeldCommit(Arc::clone(&committing)));
        let pool = pool.clone();
        let resetting =
            tokio::spawn(async move { reset_password(&pool, &owner, vec![held]).await });
        committing.reached.notified().await;
        Self {
            committing,
            resetting,
        }
    }

    pub(crate) async fn commit(self) {
        self.committing.released.notify_one();
        self.resetting.await.unwrap();
    }
}

fn instant() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap()
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(instant()))
}

fn cache(pool: &PgPool) -> CachedUserRepository {
    CachedUserRepository::new(
        Arc::new(PgUserRepository::new(pool.clone())),
        Arc::new(FakeKeyValueStore::new(clock())),
    )
}

fn mail_outbox() -> MailOutbox {
    MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    )
}

/// Removes the account of `owner` as the deletion does, to its commit.
pub(crate) async fn remove_account(pool: &PgPool, owner: User) {
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(OAuthCredentialsCleanup)];
    let removal = AccountRemoval {
        user: owner,
        revoked_at: instant(),
        outbox: Vec::new(),
    };
    PgAccountRemover::uncached(pool.clone())
        .remove(&removal, &cleanups)
        .await
        .unwrap();
}
