//! Two registrations of one address that race through the HTTP router: the unique index on the
//! normalised address leaves one account, and the loser is told so with a 409.

use serde_json::json;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::in_process::Stack;
use crate::support::database_url;

const ROUNDS: usize = 5;

#[sqlx::test(migrator = "MIGRATOR")]
async fn two_concurrent_registrations_of_one_address_in_different_case_give_one_201_and_one_409(
    pool: PgPool,
) {
    let stack = Stack::new(&database_url(&pool).await);

    for round in 0..ROUNDS {
        let body = |email: String| json!({"email": email, "initials": "RC", "password": "Granite-Lantern-3318"});
        let (first, second) = tokio::join!(
            stack.post("/api/users", body(format!("Race-{round}@Example.com"))),
            stack.post("/api/users", body(format!("race-{round}@EXAMPLE.com"))),
        );

        let mut statuses = [first.status, second.status];
        statuses.sort_unstable();
        assert_eq!(
            statuses,
            [201, 409],
            "round {round}: {} / {}",
            first.body,
            second.body
        );
        let stored: i64 =
            sqlx::query_scalar("SELECT count(*) FROM users WHERE normalized_email = $1")
                .bind(format!("race-{round}@example.com"))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, 1, "round {round}: one account remains");
    }
}
