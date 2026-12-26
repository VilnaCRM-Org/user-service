//! Valkey: the connection, its timeouts and the lifetime of the read cache.

use std::time::Duration;

use shared_infrastructure::valkey::ValkeyEndpoint;

use super::catalogue::{Fallback, group};
use super::read;

group! {
    /// The arguments of the Valkey group.
    ValkeyArgs, ValkeySettings, VALKEY {
        url: String = "VALKEY_URL" "valkey-url", Fallback::Value("redis://valkey:6379/0"), read::valkey_url,
            "`redis://` or `rediss://` URL of Valkey, or `redis+sentinel://` or `rediss+sentinel://` with the name of the primary as the path (PHP `REDIS_URL`)";
        lockout_url: String = "VALKEY_LOCKOUT_URL" "valkey-lockout-url", Fallback::Value(""), read::text,
            "URL, as `VALKEY_URL`, of the Valkey that holds the sign-in lockout counters; `VALKEY_URL` when empty (PHP `REDIS_LOCKOUT_URL`)";
        ssl_ca_file: String = "VALKEY_SSL_CA_FILE" "valkey-ssl-ca-file", Fallback::Value(""), read::text,
            "PEM file of the certificate authority of Valkey and its Sentinels, trusted in place of the public ones; the public ones when empty";
        connect_timeout: Duration = "VALKEY_CONNECT_TIMEOUT" "valkey-connect-timeout", Fallback::Value("500ms"), read::humantime,
            "Timeout of opening a Valkey connection";
        command_timeout: Duration = "VALKEY_COMMAND_TIMEOUT" "valkey-command-timeout", Fallback::Value("250ms"), read::humantime,
            "Timeout of one Valkey command";
        user_cache_ttl: Duration = "USER_CACHE_TTL_SECONDS" "user-cache-ttl-seconds", Fallback::Value("600"), read::seconds(1..=86_400),
            "Seconds a user stays in the read cache by id";
        user_email_cache_ttl: Duration = "USER_EMAIL_CACHE_TTL_SECONDS" "user-email-cache-ttl-seconds", Fallback::Value("300"), read::seconds(1..=86_400),
            "Seconds a user stays in the read cache by e-mail";
    }
}

impl ValkeySettings {
    /// The URL of the lockout counters: `VALKEY_LOCKOUT_URL`, or `VALKEY_URL` when it is empty.
    #[must_use]
    pub fn lockout_url(&self) -> &str {
        if self.lockout_url.is_empty() {
            &self.url
        } else {
            &self.lockout_url
        }
    }

    /// The certificate authority of `VALKEY_SSL_CA_FILE` for a TLS URL, or nothing.
    ///
    /// # Errors
    ///
    /// The variable and the reason, without the path, when one of the URLs speaks TLS and the file
    /// holds no certificate.
    pub fn ca_pem(&self) -> Result<Option<Vec<u8>>, (&'static str, String)> {
        let tls = [self.url.as_str(), self.lockout_url()]
            .iter()
            .any(|url| ValkeyEndpoint::parse(url).is_ok_and(|endpoint| endpoint.is_tls()));
        if !tls {
            return Ok(None);
        }
        read::ca_file("VALKEY_SSL_CA_FILE", &self.ssl_ca_file)
    }
}

#[cfg(test)]
mod tests;
