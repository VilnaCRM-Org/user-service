//! The adapters of the credential ports.
//!
//! Argon2id hashes passwords (the bcrypt hashes of the PHP service still verify) and recovery codes,
//! AES-256-GCM encrypts secrets, SHA-256 hashes single-use tokens and the operating system's random
//! source makes new tokens.

mod cipher;
mod client_gate;
mod password;
mod recovery_code;
mod token;

pub use cipher::AesGcmSecretCipher;
pub use client_gate::{ClientGate, ClientName, RequestWork, scoped};
pub use password::{Argon2PasswordHasher, ITERATIONS, MEMORY_KIB, PARALLELISM};
pub use recovery_code::Argon2RecoveryCodeHasher;
pub use token::{RandomTokenGenerator, Sha256TokenHash};
