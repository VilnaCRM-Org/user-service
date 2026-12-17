//! Two-factor authentication: the TOTP policy, the recovery codes and the [`TwoFactorStore`] port
//! that makes their consumption atomic.
//!
//! The PHP service accepts a code of the current or the previous 30 s window (SHA-1, six digits),
//! rejects a time step at or below the last accepted one, and issues eight recovery codes of the
//! form `XXXX-XXXX` that it spends one by one. The store port fixes the two guards that need an
//! atomic write: spending a recovery code and advancing the accepted time step.

pub mod enrollment;
pub mod recovery_code;
pub mod store;
pub mod totp;

pub use enrollment::{
    Enabling, EnablingEvents, EnrollmentError, EventsFailed, TwoFactorEnrollment,
};
pub use recovery_code::{RecoveryCode, RecoveryCodeGenerator};
pub use store::{TwoFactorStore, TwoFactorStoreError};
pub use totp::{TotpGenerator, TotpSetup, TotpVerifier};
