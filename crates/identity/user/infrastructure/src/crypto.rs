//! The adapters of the credential ports: bcrypt for passwords, Argon2id for recovery codes,
//! AES-256-GCM for secrets, SHA-256 for single-use tokens and the operating system's random
//! source for new tokens.

mod cipher;
mod password;
mod recovery_code;
mod token;

pub use cipher::AesGcmSecretCipher;
pub use password::{BCRYPT_COST, BcryptPasswordHasher};
pub use recovery_code::Argon2RecoveryCodeHasher;
pub use token::{RandomTokenGenerator, Sha256TokenHash};
