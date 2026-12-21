use std::sync::Arc;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::password_reset::{CredentialResetHook, PasswordResetConfirmer as _};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::persistence::{PgUserRepository, UnconfirmedTwoFactorReset};

/// The account of `populated`, with a second factor and the confirmation `confirmed`, and a
/// recovery code for it and for another account.
async fn with_second_factor(pool: &PgPool, confirmed: bool) -> User {
    let owner = crate::password_reset_confirmation::populated(pool).await;
    let owner_id = owner.id().to_string();
    sqlx::query(
        "UPDATE users SET confirmed = $2, two_factor_enabled = TRUE, two_factor_secret = 'sealed', \
         last_accepted_totp_timestep = 7 WHERE id = $1::uuid",
    )
    .bind(&owner_id)
    .bind(confirmed)
    .execute(pool)
    .await
    .unwrap();
    for (code, user) in [("c1", owner_id.as_str()), ("c2", "someone-else")] {
        sqlx::query("INSERT INTO recovery_codes (id, user_id, code_hash) VALUES ($1, $2, 'hash')")
            .bind(code)
            .bind(user)
            .execute(pool)
            .await
            .unwrap();
    }
    PgUserRepository::new(pool.clone())
        .find_by_id(&owner_id)
        .await
        .unwrap()
        .unwrap()
}

async fn reset(pool: &PgPool, owner: User) {
    let stack = crate::password_reset_confirmation::stack(pool);
    let hooks: Vec<Arc<dyn CredentialResetHook>> = vec![Arc::new(UnconfirmedTwoFactorReset)];
    stack
        .confirmer
        .confirm(
            &crate::password_reset_confirmation::confirmation(owner, 'a', 10),
            &hooks,
        )
        .await
        .unwrap();
}

async fn count(pool: &PgPool, table: &str, user: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM {table} WHERE user_id = $1"
    )))
    .bind(user)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_reset_of_an_unconfirmed_account_removes_its_second_factor_and_nobody_elses(
    pool: PgPool,
) {
    let owner = with_second_factor(&pool, false).await;
    let owner_id = owner.id().to_string();

    reset(&pool, owner).await;

    let (enabled, secret, timestep): (bool, Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT two_factor_enabled, two_factor_secret, last_accepted_totp_timestep \
         FROM users WHERE id = $1::uuid",
    )
    .bind(&owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!enabled);
    assert_eq!(secret, None);
    assert_eq!(timestep, None);
    assert_eq!(count(&pool, "recovery_codes", &owner_id).await, 0);
    assert_eq!(count(&pool, "recovery_codes", "someone-else").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_reset_of_a_confirmed_account_keeps_its_second_factor(pool: PgPool) {
    let owner = with_second_factor(&pool, true).await;
    let owner_id = owner.id().to_string();

    reset(&pool, owner).await;

    let (enabled, secret): (bool, Option<String>) = sqlx::query_as(
        "SELECT two_factor_enabled, two_factor_secret FROM users WHERE id = $1::uuid",
    )
    .bind(&owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(enabled);
    assert_eq!(secret.as_deref(), Some("sealed"));
    assert_eq!(count(&pool, "recovery_codes", &owner_id).await, 1);
}

struct Foreign;

impl user_domain::password_reset::ResetTransaction for Foreign {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[tokio::test]
async fn the_hook_refuses_a_transaction_of_another_adapter() {
    let owner = crate::support::user(1, "ann@example.com");

    let failure = UnconfirmedTwoFactorReset
        .reset(&mut Foreign, &owner)
        .await
        .unwrap_err();

    assert_eq!(
        failure.to_string(),
        "the password reset does not run on PostgreSQL"
    );
}
