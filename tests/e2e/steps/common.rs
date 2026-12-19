//! Steps about the scenario itself: the clock and the signed-in user.

use cucumber::given;
use service::bootstrap::argon2_hasher;
use user_domain::credential::PasswordHasher as _;

use crate::steps::avatar::current_user_id;
use crate::steps::profile::insert_user;
use crate::world::{AppWorld, Principal, base_config};

/// The password of the signed-in users of the PHP steps.
const DEFAULT_PASSWORD: &str = "passWORD1";

/// The minutes after which the PHP scenarios consider a pending two-factor session gone.
const PENDING_SESSION_MINUTES: u64 = 5;

#[given(expr = "{int} minutes have passed")]
async fn minutes_have_passed(world: &mut AppWorld, minutes: u64) {
    world.fakes().clock.advance_minutes(minutes);
    // As in PHP, the pending session is deleted rather than expired: a session that is exactly as
    // old as its lifetime is still valid, and the scenario means that it is not.
    let pending = world.sign_in.texts.get("pending_session_id").cloned();
    if let Some(id) = pending.filter(|_| minutes >= PENDING_SESSION_MINUTES) {
        sqlx::query("DELETE FROM pending_two_factor WHERE id = $1")
            .bind(id)
            .execute(&mut world.connect().await)
            .await
            .expect("the pending session is deleted");
    }
}

#[given(expr = "I am authenticated as user {string}")]
async fn authenticated_as_user(world: &mut AppWorld, email: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: None,
        role: None,
    });
    // As the PHP step does, the account of the address exists from now on, and its password is the default one.
    current_user_id(world).await;
    set_default_password(world).await;
}

/// The password that the PHP step gives the signed-in user.
async fn set_default_password(world: &mut AppWorld) {
    let id = current_user_id(world).await;
    let hash = argon2_hasher(&base_config())
        .hash(DEFAULT_PASSWORD)
        .await
        .expect("a hash");
    sqlx::query("UPDATE users SET password = $1, has_password = true WHERE id = $2::uuid")
        .bind(hash)
        .bind(id)
        .execute(&mut world.connect().await)
        .await
        .expect("the password is stored");
}

#[given(expr = "I am authenticated as user {string} with id {string}")]
async fn authenticated_as_user_with_id(world: &mut AppWorld, email: String, id: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: Some(id.clone()),
        role: None,
    });
    // As the PHP step does, the account with that id exists from now on.
    insert_user(world, &id, "passWORD1", true).await;
}

#[given(expr = "I am authenticated as user {string} with role {string}")]
async fn authenticated_as_user_with_role(world: &mut AppWorld, email: String, role: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: None,
        role: Some(role),
    });
    // As the PHP step does, the account of the address exists from now on.
    current_user_id(world).await;
}

#[given(expr = "I am authenticated with role {string}")]
fn authenticated_with_role(world: &mut AppWorld, role: String) {
    world.authenticate(Principal {
        email: None,
        id: None,
        role: Some(role),
    });
}
