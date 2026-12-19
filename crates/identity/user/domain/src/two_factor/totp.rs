//! The TOTP policy: parameters, the acceptance window, the provisioning URI and the ports.

use std::time::SystemTime;

/// The issuer label of the authenticator entry.
pub const ISSUER: &str = "VilnaCRM";

/// The length of a time step in seconds.
pub const PERIOD: u64 = 30;

/// The number of digits of a code.
pub const DIGITS: usize = 6;

/// The number of base32 characters of a new secret (160 bits).
pub const SECRET_LENGTH: usize = 32;

/// A new secret with the URI that an authenticator app imports.
#[derive(Clone, PartialEq, Eq)]
pub struct TotpSetup {
    /// The base32 secret.
    pub secret: String,
    /// The `otpauth://` provisioning URI.
    pub otpauth_uri: String,
}

impl std::fmt::Debug for TotpSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TotpSetup").finish_non_exhaustive()
    }
}

/// Creates the secret of a user.
pub trait TotpGenerator: std::fmt::Debug + Send + Sync {
    /// A new secret and its provisioning URI for the account `label` (the e-mail address of the
    /// user), issued by [`ISSUER`].
    fn create(&self, label: &str) -> TotpSetup;
}

/// Checks a code against a secret.
pub trait TotpVerifier: std::fmt::Debug + Send + Sync {
    /// The time step in which `code` is valid for `secret` at `now`, or `None` when the code is
    /// wrong, malformed or older than the previous window. The check never records the step.
    fn resolve_accepted_timestep(&self, secret: &str, code: &str, now: SystemTime) -> Option<i64>;
}

/// The seconds since the epoch of `now`; an instant before the epoch counts as the epoch.
#[must_use]
pub fn unix_seconds(now: SystemTime) -> u64 {
    match now.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs(),
        Err(_before_the_epoch) => 0,
    }
}

/// The time step that contains `timestamp`.
#[must_use]
pub const fn timestep_at(timestamp: u64) -> i64 {
    (timestamp / PERIOD).cast_signed()
}

/// The instants at which a code is checked: the current one, then the same instant one period
/// earlier unless that lies before the epoch. The future window is never accepted.
#[must_use]
pub const fn check_instants(now: u64) -> [Option<u64>; 2] {
    [Some(now), now.checked_sub(PERIOD)]
}

/// Whether `code` has the shape of a TOTP code: six ASCII digits.
#[must_use]
pub fn is_totp_code(code: &str) -> bool {
    code.len() == DIGITS && code.bytes().all(|byte| byte.is_ascii_digit())
}

/// The `otpauth://` URI of an entry, in the form of the PHP library: the label is
/// `<issuer>:<account>` percent-encoded as a whole and the query lists `issuer` and `secret`.
#[must_use]
pub fn provisioning_uri(issuer: &str, account: &str, secret: &str) -> String {
    format!(
        "otpauth://totp/{}?issuer={}&secret={}",
        percent_encode(&format!("{issuer}:{account}")),
        percent_encode(issuer),
        percent_encode(secret)
    )
}

/// RFC 3986 percent-encoding of everything but the unreserved characters, as PHP's `rawurlencode`.
fn percent_encode(text: &str) -> String {
    use std::fmt::Write as _;

    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            // Writing to a String cannot fail.
            let _written = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

#[cfg(test)]
mod tests;
