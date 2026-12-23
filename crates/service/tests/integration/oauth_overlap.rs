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
use shared_domain::BoxError;
use sqlx::PgPool;
use tokio::sync::Notify;
use user_domain::deletion::{
    AccountRemoval, AccountRemover as _, DeletionTransaction, UserDeletionCleanup,
};
use user_domain::user::User;
use user_infrastructure::persistence::PgAccountRemover;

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
