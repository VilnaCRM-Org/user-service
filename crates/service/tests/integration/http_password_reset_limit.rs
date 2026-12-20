//! `POST /api/reset-password` over the assembled router with the rate limiters on: an address is
//! served three times an hour and refused with 429 the fourth time, whatever its case, and the
//! answer for an address that has no account is the same as for one that has.

use std::sync::Arc;

use serde_json::json;
use shared_application::rate_limit::InMemoryBuckets;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::user::normalize_email;

use crate::in_process::Stack;
use crate::support::database_url;

async fn reset(stack: &Stack, email: &str) -> u16 {
    stack
        .post("/api/reset-password", json!({ "email": email }))
        .await
        .status
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_fourth_reset_request_of_one_address_within_the_hour_is_refused_with_429(pool: PgPool) {
    let stack =
        Stack::new(&database_url(&pool).await).with_rate_limits(Arc::new(InMemoryBuckets::new()));
    let email = "limited@reset.example";
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ('0192f0c0-0000-7000-8000-000000000001'::uuid, $1, $2, 'LR', 'x', true, true)",
    )
    .bind(email)
    .bind(normalize_email(email))
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(reset(&stack, email).await, 204);
    assert_eq!(reset(&stack, "LIMITED@reset.example").await, 204);
    assert_eq!(reset(&stack, "Limited@Reset.EXAMPLE").await, 204);
    let fourth = stack
        .post("/api/reset-password", json!({ "email": email }))
        .await;

    assert_eq!(fourth.status, 429, "{}", fourth.body);
    assert_eq!(reset(&stack, "another@reset.example").await, 204);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_without_an_account_is_limited_like_one_with_an_account(pool: PgPool) {
    let stack =
        Stack::new(&database_url(&pool).await).with_rate_limits(Arc::new(InMemoryBuckets::new()));
    let statuses = [
        reset(&stack, "ghost@reset.example").await,
        reset(&stack, "ghost@reset.example").await,
        reset(&stack, "ghost@reset.example").await,
        reset(&stack, "ghost@reset.example").await,
    ];

    assert_eq!(statuses, [204, 204, 204, 429]);
}
