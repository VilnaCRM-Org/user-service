//! Integration tests of the in-process adapters that need real time, and of the PostgreSQL adapter
//! that needs the test stack.

#[cfg(test)]
mod backlog;
#[cfg(test)]
mod cache;
#[cfg(test)]
mod clock;
#[cfg(test)]
mod fallback;
#[cfg(test)]
mod flags;
#[cfg(test)]
mod id;
#[cfg(test)]
mod key_fingerprints;
#[cfg(test)]
mod mail;
#[cfg(test)]
mod outbox;
#[cfg(test)]
mod persistence;
#[cfg(test)]
mod processed_messages;
#[cfg(test)]
mod rate_limit;
#[cfg(test)]
mod schema_conventions;
#[cfg(test)]
mod storage;
#[cfg(test)]
mod support;
#[cfg(test)]
mod valkey;
#[cfg(test)]
mod valkey_restart;
#[cfg(test)]
mod valkey_security;
