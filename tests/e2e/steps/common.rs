//! Steps about the scenario itself: the clock and the signed-in user.

use cucumber::given;

use crate::steps::avatar::current_user_id;
use crate::steps::profile::insert_user;
use crate::world::{AppWorld, Principal};

#[given(expr = "{int} minutes have passed")]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature"
)]
fn minutes_have_passed(world: &mut AppWorld, minutes: u64) {
    // The PHP step ends the pending step outright: time has passed beyond the minutes, not up to them.
    world.fakes().clock.advance_minutes(minutes);
    world
        .fakes()
        .clock
        .advance(std::time::Duration::from_secs(1));
}

#[given(expr = "I am authenticated as user {string}")]
async fn authenticated_as_user(world: &mut AppWorld, email: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: None,
        role: None,
    });
    // As the PHP step does, the account of the address exists from now on.
    current_user_id(world).await;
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
fn authenticated_as_user_with_role(world: &mut AppWorld, email: String, role: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: None,
        role: Some(role),
    });
}

#[given(expr = "I am authenticated with role {string}")]
fn authenticated_with_role(world: &mut AppWorld, role: String) {
    world.authenticate(Principal {
        email: None,
        id: None,
        role: Some(role),
    });
}
