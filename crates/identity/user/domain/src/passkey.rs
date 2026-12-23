//! The passkeys of the user context: the challenge of a WebAuthn ceremony, the credential an
//! authenticator registered, and the ports the ceremonies run through.
//!
//! The model is that of the PHP service (`PasskeyChallenge`, `PasskeyCredential` and their
//! repositories). A challenge belongs to one purpose, is claimed exactly once before it expires
//! and never at or after its expiry. A credential keeps what the PHP `CredentialRecord` kept, as
//! columns instead of one serialised blob, so that the rows the PHP service stored can be imported
//! (see the migration `20271001000000_create_passkeys` for the mapping).

pub mod challenge;
pub mod credential;
pub mod ports;
pub mod sign_up;

pub use challenge::{ChallengeContext, PasskeyChallenge, PasskeyPurpose};
pub use credential::{Backup, DEFAULT_LABEL, PasskeyCredential, PasskeyRecord, PasskeyUsage};
pub use ports::{
    ASSERTION_REQUIRED, ATTESTATION_REQUIRED, GuardedSave, INVALID_PAYLOAD, PasskeyChallengeStore,
    PasskeyCredentialStore, PasskeyError, PasskeyEventSink, PasskeyEventsFailed, PasskeyStoreError,
    PasskeyVerifier, StartedCeremony,
};
pub use sign_up::{PasskeySignUp, PasskeySignUpStore, PasskeySignUpStoreError};

#[cfg(test)]
mod tests;
