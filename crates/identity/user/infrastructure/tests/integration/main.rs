//! Integration tests of the user adapters that need the test stack: PostgreSQL (one database per
//! test, migrated from the `migrations/` directory) and Valkey.

#[cfg(test)]
mod account_removal;
#[cfg(test)]
mod cache;
#[cfg(test)]
mod confirmations;
#[cfg(test)]
mod jwt;
#[cfg(test)]
mod lockout;
#[cfg(test)]
mod passkey_challenges;
#[cfg(test)]
mod passkey_credentials;
#[cfg(test)]
mod passkey_sign_up;
#[cfg(test)]
mod password_reset_confirmation;
#[cfg(test)]
mod password_reset_tokens;
#[cfg(test)]
mod pending_two_factor;
#[cfg(test)]
mod refresh_tokens;
#[cfg(test)]
mod registrations;
#[cfg(test)]
mod sessions;
#[cfg(test)]
mod support;
#[cfg(test)]
mod two_factor;
#[cfg(test)]
mod two_factor_enrollment;
#[cfg(test)]
mod users;
