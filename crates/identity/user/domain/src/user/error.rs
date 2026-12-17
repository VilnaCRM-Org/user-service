//! The domain errors of the user aggregate.

use shared_domain::{Classified, ErrorClass};

/// The account already has a password, so an initial password cannot be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Password is already set")]
pub struct PasswordAlreadySet;

impl PasswordAlreadySet {
    /// The stable, machine-readable code of the error.
    pub const CODE: &'static str = "PASSWORD_ALREADY_SET";

    /// The translation template of the message.
    pub const TRANSLATION_TEMPLATE: &'static str = "error.password-already-set";
}

impl Classified for PasswordAlreadySet {
    fn class(&self) -> ErrorClass {
        ErrorClass::Conflict
    }
}

#[cfg(test)]
mod tests;
