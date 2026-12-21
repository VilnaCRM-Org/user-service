//! Binary entry point of the service: one call into the library.

use std::process::ExitCode;

/// The global allocator: mimalloc keeps the large, short-lived buffers of the password hash (19 MiB) in thread-local
/// pages that it reuses, where the system allocator keeps them in per-thread arenas that never shrink.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    service::run()
}
