//! Steps of the two-factor features (`signin_story_2_*.feature`), in the PHP wording.

#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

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

#[then(expr = "the response should contain {int} recovery codes")]
fn response_holds_recovery_codes(world: &mut AppWorld, count: usize) {
    let body = world.reply().json();
    let codes = body
        .get("recovery_codes")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("the body holds no recovery codes: {}", world.reply().body));
    assert_eq!(codes.len(), count);
}
