//! Integration tests of the service binary: it is spawned as a process, with a cleared environment.

#[cfg(test)]
mod account_write_races;
#[cfg(test)]
mod audit_redaction;
#[cfg(test)]
mod authenticator;
#[cfg(test)]
mod bootstrap;
#[cfg(test)]
mod broker_outage;
#[cfg(test)]
mod check_config;
#[cfg(test)]
mod event_subscribers;
#[cfg(test)]
mod export;
#[cfg(test)]
mod fallback_store;
#[cfg(test)]
mod gateway_open_routes;
#[cfg(test)]
mod healthcheck;
#[cfg(test)]
mod held_bodies;
#[cfg(test)]
mod http_password_reset_limit;
#[cfg(test)]
mod http_registration_race;
#[cfg(test)]
mod in_process;
#[cfg(test)]
mod key_guard;
#[cfg(test)]
mod mail_relay;
#[cfg(test)]
mod migrate;
#[cfg(test)]
mod migrations;
#[cfg(test)]
mod oauth_code_replay;
#[cfg(test)]
mod oauth_deletion;
#[cfg(test)]
mod oauth_overlap;
#[cfg(test)]
mod oauth_refresh_race;
#[cfg(test)]
mod oauth_revocation;
#[cfg(test)]
mod oauth_stress;
#[cfg(test)]
mod oauth_token;
#[cfg(test)]
mod panic;
#[cfg(test)]
mod password_cap;
#[cfg(test)]
mod rate_limit;
#[cfg(test)]
mod register_oauth_client;
#[cfg(test)]
mod request_limits;
#[cfg(test)]
mod seed_oauth_client;
#[cfg(test)]
mod seed_schemathesis;
#[cfg(test)]
mod serve;
#[cfg(test)]
mod single_pool;
#[cfg(test)]
mod social_reset;
#[cfg(test)]
mod support;
#[cfg(test)]
mod timeouts;
#[cfg(test)]
mod unconfirmed_accounts;
#[cfg(test)]
mod user_read;

#[cfg(test)]
mod valkey_fallback;
#[cfg(test)]
mod valkey_loss;
#[cfg(test)]
mod worker_broker;
#[cfg(test)]
mod worker_commands;
