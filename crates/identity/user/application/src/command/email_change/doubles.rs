//! The store of the e-mail change tokens, in memory, for the tests of the handlers.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use shared_domain::Uuid;
use test_support::users::record;
use user_domain::email_change::{
    Applied, Claim, EmailChangeError, EmailChangeStore, RequestKind, SettleWrites, Settlement,
    Writes,
};
use user_domain::session::RevokedCount;
use user_domain::user::User;

pub(crate) const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

/// What a presented token was settled with, as the double saw it.
#[derive(Debug, Clone)]
pub(crate) struct Presented {
    pub(crate) kind: RequestKind,
    pub(crate) token_hash: String,
    pub(crate) written: Option<Writes>,
    pub(crate) user: Option<std::sync::Arc<User>>,
}

/// Answers `owner` and `settlement` as it was told and keeps what it saw.
#[derive(Debug)]
pub(crate) struct FakeEmailChanges {
    pub(crate) owner: Result<Option<Uuid>, EmailChangeError>,
    pub(crate) settlement: Result<Settlement, EmailChangeError>,
    pub(crate) revoked: u64,
    pub(crate) presented: Mutex<Vec<Presented>>,
}

impl FakeEmailChanges {
    pub(crate) fn settling(settlement: Settlement) -> Self {
        Self {
            owner: Ok(Some(Uuid::parse(OWNER).unwrap())),
            settlement: Ok(settlement),
            revoked: 4,
            presented: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn failing(error: EmailChangeError) -> Self {
        Self {
            settlement: Err(error),
            ..Self::settling(Settlement::NotFound)
        }
    }

    pub(crate) fn only(&self) -> Presented {
        let presented = self
            .presented
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(presented.len(), 1, "one token was presented");
        presented[0].clone()
    }
}

#[async_trait]
impl EmailChangeStore for FakeEmailChanges {
    async fn owner(
        &self,
        _kind: RequestKind,
        _token_hash: &str,
    ) -> Result<Option<Uuid>, EmailChangeError> {
        self.owner
    }

    async fn settle(
        &self,
        claim: &Claim<'_>,
        writes: SettleWrites<'_>,
    ) -> Result<Settlement, EmailChangeError> {
        let settlement = self.settlement?;
        let mut presented = Presented {
            kind: claim.kind,
            token_hash: claim.token_hash.to_owned(),
            written: None,
            user: None,
        };
        if matches!(settlement, Settlement::Confirmed(_) | Settlement::Cancelled) {
            let mut user = User::restore(record(OWNER, "old@example.com"));
            if claim.kind == RequestKind::Confirm {
                user.complete_email_change("new@example.com", claim.context);
            }
            presented.written = Some(writes(Applied {
                kind: claim.kind,
                user: &mut user,
                previous_email: "old@example.com",
                revoked: RevokedCount {
                    sessions: self.revoked,
                    refresh_tokens: 9,
                },
            })?);
            presented.user = Some(std::sync::Arc::new(user));
        }
        self.presented
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(presented);
        Ok(settlement)
    }
}
