//! Steps of the two-factor features (`signin_story_2_*.feature`), in the PHP wording.

use cucumber::then;
use user_domain::user::normalize_email;

use crate::world::AppWorld;

#[then(expr = "user with email {string} should have two-factor disabled")]
async fn user_has_two_factor_disabled(world: &mut AppWorld, email: String) {
    let mut connection = world.connect().await;
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT two_factor_enabled FROM users WHERE normalized_email = $1")
            .bind(normalize_email(&email))
            .fetch_optional(&mut connection)
            .await
            .expect("read the account");
    assert_eq!(
        enabled,
        Some(false),
        "the account of {email} has two-factor authentication on, or does not exist"
    );
}
