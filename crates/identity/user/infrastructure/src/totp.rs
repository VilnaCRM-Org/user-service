//! The TOTP adapters: secret generation, code verification and recovery-code generation.
//!
//! Codes are SHA-1, six digits, 30 s steps counted from the epoch, the parameters of the PHP
//! service. The window rule (the current and the previous step) lives in the domain layer.

use std::time::SystemTime;

use rand::RngExt as _;
use totp_rs::{Builder, Secret, Totp};
use user_domain::two_factor::recovery_code::{self, SEGMENT_LENGTH};
use user_domain::two_factor::totp::{
    DIGITS, ISSUER, SECRET_LENGTH, check_instants, is_totp_code, provisioning_uri, timestep_at,
    unix_seconds,
};
use user_domain::two_factor::{RecoveryCodeGenerator, TotpGenerator, TotpSetup, TotpVerifier};

/// The base32 alphabet of RFC 4648.
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Creates secrets of 32 base32 characters from the operating system's random source.
#[derive(Debug, Clone, Copy, Default)]
pub struct RandomTotpGenerator;

impl TotpGenerator for RandomTotpGenerator {
    fn create(&self, label: &str) -> TotpSetup {
        let mut bytes = [0_u8; SECRET_LENGTH];
        rand::rng().fill(bytes.as_mut_slice());
        let secret = secret_from_bytes(&bytes);
        TotpSetup {
            otpauth_uri: provisioning_uri(ISSUER, label, &secret),
            secret,
        }
    }
}

/// Maps each byte to one base32 character through its low five bits, which is uniform.
fn secret_from_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .filter_map(|byte| BASE32.get(usize::from(byte & 0x1f)))
        .map(|character| char::from(*character))
        .collect()
}

/// Verifies codes with `totp-rs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TotpRsVerifier;

impl TotpRsVerifier {
    fn totp_of(secret: &str) -> Option<Totp> {
        let secret = Secret::try_from_base32(secret).ok()?;
        if secret.as_bytes().is_empty() {
            return None;
        }
        Some(
            Builder::new()
                .with_secret(secret)
                .with_digits(u8::try_from(DIGITS).unwrap_or(6))
                .with_skew(0)
                .build_noncompliant(),
        )
    }
}

impl TotpVerifier for TotpRsVerifier {
    fn resolve_accepted_timestep(&self, secret: &str, code: &str, now: SystemTime) -> Option<i64> {
        if !is_totp_code(code) {
            return None;
        }
        let totp = Self::totp_of(secret)?;
        check_instants(unix_seconds(now))
            .into_iter()
            .flatten()
            .find(|instant| totp.check(code, *instant).is_some())
            .map(timestep_at)
    }
}

/// Generates recovery codes from the operating system's random source.
#[derive(Debug, Clone, Copy, Default)]
pub struct RandomRecoveryCodeGenerator;

impl RecoveryCodeGenerator for RandomRecoveryCodeGenerator {
    fn generate(&self) -> String {
        generate_with(|bytes| rand::rng().fill(bytes))
    }
}

/// Draws bytes until eight of them are usable.
fn generate_with(mut draw: impl FnMut(&mut [u8])) -> String {
    let mut bytes = [0_u8; SEGMENT_LENGTH * 2];
    loop {
        draw(bytes.as_mut_slice());
        if let Some(code) = recovery_code::code_from_bytes(&bytes) {
            return code;
        }
    }
}

#[cfg(test)]
mod tests;
