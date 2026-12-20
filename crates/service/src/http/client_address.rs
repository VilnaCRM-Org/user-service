//! The address of the client: the peer, or what a trusted gateway says (PHP `TRUSTED_PROXIES`).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderName;
use axum::middleware::Next;
use axum::response::Response;
use shared_domain::{Counter, Metrics};

use crate::config::read::Cidr;

pub use shared_application::http::ClientAddress;

/// Which peers may name the client, and in which header.
#[derive(Debug, Clone)]
pub struct ClientAddressPolicy {
    header: HeaderName,
    trusted: Vec<Cidr>,
    metrics: Arc<dyn Metrics>,
}

impl ClientAddressPolicy {
    /// The policy for the trusted `networks` that name the client in `header`.
    #[must_use]
    pub fn new(header: HeaderName, trusted: Vec<Cidr>, metrics: Arc<dyn Metrics>) -> Self {
        Self {
            header,
            trusted,
            metrics,
        }
    }

    fn trusts(&self, peer: IpAddr) -> bool {
        self.trusted.iter().any(|network| contains(network, peer))
    }

    /// The client behind `peer` when the peer is trusted, otherwise the peer itself, counting the
    /// forwarded header of an untrusted peer.
    ///
    /// The header is read as PHP `TRUSTED_PROXIES` does: from the right, where the trusted
    /// gateways appended their entries, skipping the addresses of trusted networks; the first
    /// that is not trusted is the client. The entries on its left are written by the client and
    /// never read. When every entry is trusted the leftmost is the client. An entry that is not
    /// an address stops the walk and leaves the peer, the conservative choice: nothing to its
    /// left can be believed.
    fn resolve(&self, peer: IpAddr, forwarded: Option<&str>) -> IpAddr {
        let Some(forwarded) = forwarded else {
            return peer;
        };
        if !self.trusts(peer) {
            self.metrics.increment(Counter::ClientAddressFallbacks, &[]);
            return peer;
        }
        let mut leftmost = None;
        for part in forwarded.rsplit(',') {
            let Ok(address) = part.trim().parse::<IpAddr>() else {
                return peer;
            };
            if !self.trusts(address) {
                return address;
            }
            leftmost = Some(address);
        }
        leftmost.unwrap_or(peer)
    }
}

/// Whether `address` is in `network`; the two must be of the same family.
fn contains(network: &Cidr, address: IpAddr) -> bool {
    let (bits, base, candidate) = match (network.address, address) {
        (IpAddr::V4(base), IpAddr::V4(candidate)) => (
            32_u32,
            u128::from(base.to_bits()),
            u128::from(candidate.to_bits()),
        ),
        (IpAddr::V6(base), IpAddr::V6(candidate)) => (128, base.to_bits(), candidate.to_bits()),
        _ => return false,
    };
    let host_bits = bits.saturating_sub(u32::from(network.prefix));
    let mask = u128::MAX.checked_shl(host_bits).unwrap_or(0);
    base & mask == candidate & mask
}

/// Stores the [`ClientAddress`] in the request; without a peer address nothing is stored.
pub async fn resolve_client_address(
    State(policy): State<Arc<ClientAddressPolicy>>,
    mut request: Request,
    next: Next,
) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    if let Some(peer) = peer {
        let forwarded = request
            .headers()
            .get(&policy.header)
            .and_then(|value| value.to_str().ok());
        let address = policy.resolve(peer, forwarded);
        request.extensions_mut().insert(ClientAddress(address));
    }
    next.run(request).await
}

#[cfg(test)]
mod tests;
