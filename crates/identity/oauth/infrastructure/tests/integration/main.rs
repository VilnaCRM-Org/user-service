//! Integration tests of the OAuth tables against the PostgreSQL of the test stack.

#[cfg(test)]
mod access_token;
#[cfg(test)]
mod authorization_code;
#[cfg(test)]
mod client;
#[cfg(test)]
mod reaper;
#[cfg(test)]
mod refresh_token;
#[cfg(test)]
mod revoker;
#[cfg(test)]
mod schema;
#[cfg(test)]
mod support;
