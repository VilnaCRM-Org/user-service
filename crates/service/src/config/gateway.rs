//! Gateway trust: which peer may tell the service the address of the client.

use super::catalogue::{Fallback, group};
use super::read::{self, Cidr};

group! {
    /// The arguments of the gateway group.
    GatewayArgs, GatewaySettings, GATEWAY {
        client_ip_header: String = "GATEWAY_CLIENT_IP_HEADER" "gateway-client-ip-header", Fallback::Value("x-forwarded-for"), read::header_name,
            "Header in which the trusted gateway passes the client address (PHP `TRUSTED_HEADERS`)";
        trusted_cidrs: Vec<Cidr> = "GATEWAY_TRUSTED_CIDRS" "gateway-trusted-cidrs", Fallback::Value("127.0.0.1/32"), read::cidrs,
            "Comma-separated networks of the gateway peers that are trusted (PHP `TRUSTED_PROXIES`)";
    }
}
