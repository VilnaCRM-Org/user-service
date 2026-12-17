//! Who may read which record.

use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::User;

/// The caller when it holds `ROLE_USER`: `is_granted('ROLE_USER')`.
#[must_use]
pub fn user_role(caller: Option<&Principal>) -> Option<&Principal> {
    caller.filter(|principal| principal.has_role(ROLE_USER))
}

/// Whether the caller owns the record: `object.getId() == user.getId().__toString()` on top of the
/// role.
#[must_use]
pub fn owns(caller: Option<&Principal>, user: &User) -> bool {
    user_role(caller).is_some_and(|principal| principal.subject() == user.id().to_string())
}

#[cfg(test)]
mod tests;
