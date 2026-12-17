//! The domain events of the user aggregate, with the names and the data of the PHP events.

use std::time::SystemTime;

use shared_domain::{DomainEvent, Uuid};

/// The identity and the time that one command gives to every event it raises.
///
/// One command may raise several events that share an `event_id` and differ in their type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventContext {
    /// Identifier of the events.
    pub event_id: Uuid,
    /// When they happened.
    pub occurred_at: SystemTime,
}

macro_rules! user_event {
    (
        $(#[$meta:meta])*
        $name:ident, $kind:literal { $($(#[$field_meta:meta])* $field:ident: $ty:ty),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name {
            /// Identifier of the event.
            pub event_id: Uuid,
            /// When it happened.
            pub occurred_at: SystemTime,
            /// Identifier of the user.
            pub user_id: Uuid,
            $($(#[$field_meta])* pub $field: $ty,)*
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

user_event! {
    /// A user registered.
    UserRegistered, "user.registered" {
        /// The e-mail address of the account.
        email: String,
    }
}

user_event! {
    /// The e-mail address of a user was confirmed with a confirmation token.
    UserConfirmed, "user.confirmed" {
        /// The value of the confirmation token.
        token_value: String,
    }
}

user_event! {
    /// A user was updated.
    UserUpdated, "user.updated" {
        /// The current e-mail address.
        email: String,
        /// The address before the update, when it changed.
        previous_email: Option<String>,
        /// Whether the full name changed.
        full_name_changed: bool,
    }
}

user_event! {
    /// A user asked to change the e-mail address.
    EmailChangeRequested, "email.change_requested" {
        /// The current address.
        old_email: String,
        /// The requested address.
        new_email: String,
    }
}

user_event! {
    /// A user confirmed the new e-mail address.
    EmailChanged, "email.changed" {
        /// The address that is now current.
        new_email: String,
        /// The address before the change.
        old_email: String,
    }
}

user_event! {
    /// The password of a user changed.
    PasswordChanged, "password.changed" {
        /// The e-mail address of the account.
        email: String,
    }
}

user_event! {
    /// A user was deleted.
    UserDeleted, "user.deleted" {
        /// The e-mail address of the account.
        email: String,
    }
}

user_event! {
    /// A user turned two-factor authentication on.
    TwoFactorEnabled, "user.two_factor_enabled" {}
}

user_event! {
    /// A user turned two-factor authentication off.
    TwoFactorDisabled, "user.two_factor_disabled" {}
}

user_event! {
    /// Every session of a user except, possibly, the current one was revoked at once.
    AllSessionsRevoked, "user.all_sessions_revoked" {
        /// Why the sessions were revoked, one of the reasons of `RevocationReason`.
        reason: String,
        /// How many sessions were revoked.
        revoked_count: u64,
    }
}

#[cfg(test)]
mod tests;
