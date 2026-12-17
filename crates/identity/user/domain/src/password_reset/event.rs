//! The events of a password reset (the request and its confirmation), with the names of the PHP events.
//!
//! Neither carries the token or the address: they hold the id of the user only, so that no
//! outbox row, topic message or dead-letter entry holds a secret.

use std::time::SystemTime;

use shared_domain::{DomainEvent, Uuid};

macro_rules! reset_event {
    ($(#[$meta:meta])* $name:ident, $kind:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name {
            /// Identifier of the event.
            pub event_id: Uuid,
            /// When it happened.
            pub occurred_at: SystemTime,
            /// Identifier of the user.
            pub user_id: Uuid,
        }

        impl $name {
            /// The wire name of the event type.
            pub const EVENT_TYPE: &'static str = $kind;
        }

        impl DomainEvent for $name {
            fn event_id(&self) -> Uuid {
                self.event_id
            }

            fn aggregate_id(&self) -> Uuid {
                self.user_id
            }

            fn occurred_at(&self) -> SystemTime {
                self.occurred_at
            }

            fn event_type(&self) -> &'static str {
                Self::EVENT_TYPE
            }
        }
    };
}

reset_event! {
    /// A password reset was requested for the account.
    PasswordResetRequested, "user.password_reset_requested"
}

reset_event! {
    /// The mail with the reset link of a request was queued.
    PasswordResetEmailSent, "user.password_reset_email_sent"
}

reset_event! {
    /// The password of the account was reset with a token.
    PasswordResetConfirmed, "user.password_reset_confirmed"
}

#[cfg(test)]
mod tests;
