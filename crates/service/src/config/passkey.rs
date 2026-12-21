//! Passkeys: the relying party, its allowed origins and the production gate.

use std::time::Duration;

use super::catalogue::{Fallback, group};
use super::read;

group! {
    /// The arguments of the passkey group.
    PasskeyArgs, PasskeySettings, PASSKEY {
        rp_id: String = "PASSKEY_RP_ID" "passkey-rp-id", Fallback::Value("localhost"), read::non_empty,
            "Relying party id, the registrable domain of the frontend";
        rp_name: String = "PASSKEY_RP_NAME" "passkey-rp-name", Fallback::Value("VilnaCRM User Service"), read::non_empty,
            "Relying party name shown by the authenticator";
        allowed_origins: Vec<String> = "PASSKEY_ALLOWED_ORIGINS" "passkey-allowed-origins", Fallback::Value("http://localhost,https://localhost,http://localhost:8080"), read::origins,
            "Comma-separated origins that may start a passkey ceremony";
        timeout: Duration = "PASSKEY_TIMEOUT_SECONDS" "passkey-timeout-seconds", Fallback::Value("300"), read::seconds(1..=3_600),
            "Seconds a ceremony may take in the browser";
        challenge_ttl: Duration = "PASSKEY_CHALLENGE_TTL_SECONDS" "passkey-challenge-ttl-seconds", Fallback::Value("300"), read::seconds(1..=3_600),
            "Seconds a challenge stays valid";
        production_traffic_enabled: bool = "PASSKEY_PRODUCTION_TRAFFIC_ENABLED" "passkey-production-traffic-enabled", Fallback::Value("false"), read::flag,
            "Whether passkeys are open to production traffic";
        production_monitoring_ready: bool = "PASSKEY_PRODUCTION_MONITORING_READY" "passkey-production-monitoring-ready", Fallback::Value("false"), read::flag,
            "Whether the passkey monitoring is in place, which production traffic requires";
    }
}
