//! Steps about the scenario itself: the clock and the signed-in user.

use cucumber::given;

use crate::world::{AppWorld, Principal};

#[given(expr = "{int} minutes have passed")]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature"
)]
fn minutes_have_passed(world: &mut AppWorld, minutes: u64) {
    world.fakes().clock.advance_minutes(minutes);
}

#[given(expr = "I am authenticated as user {string}")]
fn authenticated_as_user(world: &mut AppWorld, email: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: None,
        role: None,
    });
}

#[given(expr = "I am authenticated as user {string} with id {string}")]
fn authenticated_as_user_with_id(world: &mut AppWorld, email: String, id: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: Some(id),
        role: None,
    });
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
