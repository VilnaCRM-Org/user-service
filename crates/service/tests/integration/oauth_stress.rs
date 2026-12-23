//! Rounds of token requests that race the changes which end the credentials of an account, over
//! PostgreSQL: no round deadlocks, every change commits and no token stays usable.

use std::sync::Arc;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::users::record;
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::persistence::PgUserRepository;

use crate::oauth_overlap::Ending;

const ROUNDS: usize = 12;
/// Enough rows per user for two revocations to meet them in different orders.
const TOKENS: usize = 24;

/// A user of its own for the round, so that a removed account is not stored again.
async fn owner_of_round(pool: &PgPool, round: usize, address: &str) -> User {
    let id = format!("00000000-0000-4000-8000-{round:012}");
    let owner = User::restore(record(&id, address));
    PgUserRepository::new(pool.clone())
        .save(&owner)
        .await
        .unwrap();
    owner
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn refreshes_presented_twice_during_changes_never_deadlock(pool: PgPool) {
    let changes = [
        None,
        Some(Ending::SignOutAll),
        Some(Ending::PasswordChange),
        Some(Ending::PasswordReset),
    ];
    let rig = crate::oauth_refresh_race::real_rig(&pool).await;
    for round in 0..ROUNDS {
        let change = changes.iter().cycle().nth(round).copied().unwrap();
        let address = format!("round-{round}@example.com");
        let owner = owner_of_round(&pool, round, &address).await;
        let mut bodies = Vec::new();
        for _ in 0..TOKENS {
            bodies.push(rig.body_of_a_pair(&address).await);
        }
        let requests: Vec<_> = bodies
            .iter()
            .chain(&bodies)
            .map(|body| rig.present_later(body.clone()))
            .collect();
        let changing = {
            let pool = pool.clone();
            tokio::spawn(async move {
                match change {
                    Some(change) => change.apply(&pool, &owner).await,
                    None => crate::oauth_overlap::remove_account(&pool, owner).await,
                }
            })
        };

        changing.await.unwrap();
        for request in requests {
            let failed = request.await.unwrap();
            assert!(
                !failed,
                "round {round} {change:?}: a request found the store unavailable"
            );
        }
        assert_eq!(live(&pool, &address).await, 0, "round {round} {change:?}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn exchanges_presented_twice_during_changes_never_deadlock(pool: PgPool) {
    let changes = [
        None,
        Some(Ending::SignOutAll),
        Some(Ending::PasswordChange),
        Some(Ending::PasswordReset),
    ];
    let rig = Arc::new(crate::oauth_code_replay::real_rig(&pool).await);
    for round in 0..ROUNDS {
        let change = changes.iter().cycle().nth(round).copied().unwrap();
        let address = format!("round-{round}@example.com");
        let owner = owner_of_round(&pool, round, &address).await;
        let mut bodies = Vec::new();
        for token in 0..TOKENS {
            bodies.push(
                rig.body_of_a_code(&format!("code-{round}-{token}"), &address)
                    .await,
            );
        }
        let requests: Vec<_> = bodies
            .iter()
            .chain(&bodies)
            .map(|body| rig.exchange_later(body.clone()))
            .collect();
        let changing = {
            let pool = pool.clone();
            tokio::spawn(async move {
                match change {
                    Some(change) => change.apply(&pool, &owner).await,
                    None => crate::oauth_overlap::remove_account(&pool, owner).await,
                }
            })
        };

        changing.await.unwrap();
        for request in requests {
            let failed = request.await.unwrap();
            assert!(
                !failed,
                "round {round} {change:?}: a request found the store unavailable"
            );
        }
        assert_eq!(live(&pool, &address).await, 0, "round {round} {change:?}");
    }
}

/// The access and refresh tokens of the address that are not revoked.
async fn live(pool: &PgPool, address: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM oauth2_access_tokens \
         WHERE user_identifier = $1 AND revoked = FALSE) \
         + (SELECT count(*) FROM oauth2_refresh_tokens \
         WHERE user_identifier = $1 AND revoked = FALSE)",
    )
    .bind(address)
    .fetch_one(pool)
    .await
    .unwrap()
}
