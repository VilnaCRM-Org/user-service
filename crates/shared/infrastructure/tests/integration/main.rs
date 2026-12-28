//! Integration tests of the in-process adapters that need real time, and of the PostgreSQL adapters that need
//! the test stack.

#[cfg(test)]
mod cache;
#[cfg(test)]
mod clock;
#[cfg(test)]
mod flags;
#[cfg(test)]
mod id;
#[cfg(test)]
mod kafka;
#[cfg(test)]
mod outbox;
#[cfg(test)]
mod persistence;
#[cfg(test)]
mod processed_messages;
#[cfg(test)]
mod support;
