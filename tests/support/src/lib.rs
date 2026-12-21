//! Test doubles, fixtures and seeded random data shared by the unit, integration and end-to-end
//! tests. This crate is test code: it is excluded from coverage and mutation by path.

pub mod account_removal;
pub mod bus;
pub mod cache;
pub mod clock;
pub mod confirmations;
pub mod exercise;
pub mod flags;
pub mod id;
pub mod keys;
pub mod kv;
pub mod log;
pub mod mailer;
pub mod object_store;
pub mod probe;
pub mod provider;
pub mod provider_server;
pub mod registrations;
pub mod seed;
pub mod sessions;
pub mod users;

/// Runs a future that completes without waiting for anything, such as the doubles of this crate.
#[cfg(test)]
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}
