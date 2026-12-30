//! Integration tests of the user adapters that need the test stack: PostgreSQL (one database per
//! test, migrated from the `migrations/` directory) and Valkey.

#[cfg(test)]
mod account_removal;
#[cfg(test)]
mod batch_registrations;
#[cfg(test)]
mod cache;
#[cfg(test)]
mod confirmations;
#[cfg(test)]
mod email_change_requests;
#[cfg(test)]
mod jwt;
#[cfg(test)]
mod lockout;
#[cfg(test)]
mod mail_records;
#[cfg(test)]
mod notification_queue;
#[cfg(test)]
mod passkey_challenges;
#[cfg(test)]
mod passkey_credentials;
#[cfg(test)]
mod passkey_events;
#[cfg(test)]
mod passkey_sign_up;
#[cfg(test)]
mod password_reset_confirmation;
#[cfg(test)]
mod password_reset_tokens;
#[cfg(test)]
mod pending_two_factor;
#[cfg(test)]
mod profile_updates;
#[cfg(test)]
mod reaper;
#[cfg(test)]
mod refresh_tokens;
#[cfg(test)]
mod registrations;
#[cfg(test)]
mod sessions;
#[cfg(test)]
mod sign_out;
#[cfg(test)]
mod signup_mail_quota;
#[cfg(test)]
mod social_identities;
#[cfg(test)]
mod social_state;
#[cfg(test)]
mod support;
#[cfg(test)]
mod two_factor;
#[cfg(test)]
mod two_factor_enrollment;
#[cfg(test)]
mod two_factor_reset;
#[cfg(test)]
mod users;
