//! Sessions, refresh tokens and the pending second-factor step of a sign-in.
//!
//! The entities hold the PHP rules (expiry, the grace window of a rotated refresh token, the limit
//! of failed second-factor attempts). The [`SessionStore`] port fixes the atomic guards that make
//! rotation, revocation and the hand-off to the second factor race-free: each guard is one
//! conditional write whose result says who won.

pub mod auth_session;
pub mod event;
pub mod pending_two_factor;
pub mod refresh_token;
pub mod revocation;
pub mod sign_out;
pub mod store;

pub use auth_session::{ClientContext, Session};
pub use event::AllSessionsRevoked;
pub use pending_two_factor::{MAX_FAILED_ATTEMPTS, PENDING_TWO_FACTOR_TTL, PendingTwoFactor};
pub use refresh_token::{GRACE_WINDOW, RefreshToken, RotationOutcome};
pub use revocation::{RevocationReason, UnknownRevocationReason};
pub use sign_out::{SessionRevoked, SessionSignOut, SignOutError};
pub use store::{RevokedCount, SessionStore, SessionStoreError};
