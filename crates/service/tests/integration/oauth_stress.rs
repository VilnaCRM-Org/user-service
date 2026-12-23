//! Rounds of token requests that race the changes which end the credentials of an account, over
//! PostgreSQL: no round deadlocks, every change commits and no token stays usable.

use std::sync::Arc;

use oauth_domain::client::ClientId;
use oauth_domain::repository::CredentialsRevoker as _;
use oauth_infrastructure::persistence::credentials_revoker::PgCredentialsRevoker;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::users::record;
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::persistence::PgUserRepository;

use crate::oauth_overlap::Ending;

const ROUNDS: usize = 15;
/// Enough rows per user for two revocations to meet them in different orders.
const TOKENS: usize = 24;
/// Enough copies of one pair for two revocations of them to overlap in every run.
const FAMILY: usize = 200;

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
        Some(Ending::EmailChange),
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
        Some(Ending::EmailChange),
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

/// Gives the address `FAMILY` copies of each of its stored token pairs, as the
/// rotations of one code leave them. They are stored against the order of their identifiers.
async fn grow_family(pool: &PgPool, address: &str) {
    for statement in [
        "INSERT INTO oauth2_access_tokens SELECT (jsonb_populate_record(stored, \
         jsonb_build_object('identifier', md5(number::text || stored.identifier)))).* \
         FROM oauth2_access_tokens AS stored, generate_series(1, $2) AS number \
         WHERE stored.user_identifier = $1 ORDER BY md5(number::text || stored.identifier) DESC",
        "INSERT INTO oauth2_refresh_tokens SELECT (jsonb_populate_record(stored, \
         jsonb_build_object('identifier', md5(number::text || stored.identifier), \
         'access_token', md5(number::text || stored.access_token)))).* \
         FROM oauth2_refresh_tokens AS stored, generate_series(1, $2) AS number \
         WHERE stored.user_identifier = $1",
    ] {
        sqlx::query(statement)
            .bind(address)
            .bind(i32::try_from(FAMILY).unwrap())
            .execute(pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn replays_of_a_rotated_code_during_changes_never_deadlock(pool: PgPool) {
    let rig = crate::oauth_code_replay::real_rig(&pool).await;
    for round in 0..ROUNDS {
        let address = format!("round-{round}@example.com");
        let owner = owner_of_round(&pool, round, &address).await;
        let body = rig.body_of_a_code(&format!("code-{round}"), &address).await;
        assert!(!rig.exchange_later(body.clone()).await.unwrap());
        grow_family(&pool, &address).await;
        let replays: Vec<_> = (0..4).map(|_| rig.exchange_later(body.clone())).collect();
        let changing = {
            let pool = pool.clone();
            tokio::spawn(async move { crate::oauth_overlap::remove_account(&pool, owner).await })
        };

        changing.await.unwrap();
        for replay in replays {
            let failed = replay.await.unwrap();
            assert!(
                !failed,
                "round {round}: a replay found the store unavailable"
            );
        }
        assert_eq!(live(&pool, &address).await, 0, "round {round}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_client_revocation_during_a_removal_never_deadlocks(pool: PgPool) {
    let rig = crate::oauth_refresh_race::real_rig(&pool).await;
    let revoker = PgCredentialsRevoker::new(pool.clone());
    let client = ClientId::parse("ClientCredId").unwrap();
    for round in 0..ROUNDS {
        let address = format!("round-{round}@example.com");
        let owner = owner_of_round(&pool, round, &address).await;
        rig.body_of_a_pair(&address).await;
        grow_family(&pool, &address).await;
        let revoking = {
            let (revoker, client) = (revoker.clone(), client.clone());
            tokio::spawn(async move { revoker.revoke_for_client(&client).await })
        };
        let changing = {
            let pool = pool.clone();
            tokio::spawn(async move { crate::oauth_overlap::remove_account(&pool, owner).await })
        };

        changing.await.unwrap();
        assert!(revoking.await.unwrap().is_ok(), "round {round}");
        assert_eq!(live(&pool, &address).await, 0, "round {round}");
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
