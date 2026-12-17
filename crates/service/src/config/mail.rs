//! Mail: the sender, the SMTP relay and the key of the encrypted mail payloads.

use std::time::Duration;

use super::catalogue::{Fallback, group};
use super::read::{self, Secret};

group! {
    /// The arguments of the mail group.
    MailArgs, MailSettings, MAIL {
        sender: String = "MAIL_SENDER" "mail-sender", Fallback::Value("vilnaCRM@example.com"), read::non_empty,
            "Address that every mail is sent from";
        smtp_host: String = "SMTP_HOST" "smtp-host", Fallback::Value("mailer"), read::non_empty,
            "Host of the SMTP relay (PHP `MAILER_DSN`)";
        smtp_port: u16 = "SMTP_PORT" "smtp-port", Fallback::Value("1025"), read::int(1..=65_535),
            "Port of the SMTP relay";
        smtp_username: String = "SMTP_USERNAME" "smtp-username", Fallback::Value(""), read::text,
            "User name at the SMTP relay; no authentication when empty";
        smtp_password: Secret = "SMTP_PASSWORD" "smtp-password", Fallback::Value(""), read::secret,
            "Password at the SMTP relay";
        smtp_encryption: String = "SMTP_ENCRYPTION" "smtp-encryption", Fallback::Value("none"), read::one_of(&["none", "starttls", "tls"]),
            "Transport security of the SMTP relay: none, starttls or tls";
        smtp_timeout: Duration = "SMTP_TIMEOUT" "smtp-timeout", Fallback::Value("5s"), read::humantime,
            "Timeout of one SMTP exchange";
        payload_encryption_key: Secret = "MAIL_PAYLOAD_ENCRYPTION_KEY" "mail-payload-encryption-key", Fallback::Value(""), read::secret,
            "Key that encrypts the payload of a pending mail; a non-development value is required in prod";
    }
}
