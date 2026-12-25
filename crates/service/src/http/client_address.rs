//! The address of the client: the peer, or what a trusted gateway says (PHP `TRUSTED_PROXIES`).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use shared_domain::{Counter, Metrics};

use crate::config::read::Cidr;

pub use shared_application::http::ClientAddress;

/// The address of a request when it stands for one client alone. It is absent for a request of a
/// trusted network (the gateway itself) and for a forwarded header that is not believed, which is
/// how a gateway that is not trusted shows: a limit on such an address would hit every client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OwnAddress(pub(crate) IpAddr);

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

    /// Whether `address`, resolved for `peer`, is the address of one client alone.
    fn is_own(&self, address: IpAddr, peer: IpAddr, forwarded: bool) -> bool {
        !self.trusts(address) && (!forwarded || self.trusts(peer.to_canonical()))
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
    fn resolve(&self, peer: IpAddr, forwarded: Option<&[u8]>) -> IpAddr {
        let peer = peer.to_canonical();
        let Some(forwarded) = forwarded else {
            return peer;
        };
        if !self.trusts(peer) {
            self.metrics.increment(Counter::ClientAddressFallbacks, &[]);
            return peer;
        }
        let mut leftmost = None;
        for part in forwarded.rsplit(|byte| *byte == b',') {
            let Some(address) = entry_address(part) else {
                self.metrics.increment(Counter::ClientAddressFallbacks, &[]);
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

/// The address of one entry of the header, in its canonical form (an IPv4-mapped address is the
/// IPv4 address). A port, the brackets of an IPv6 address and a zone id are dropped; an entry that
/// is not ASCII text of an address is `None`.
fn entry_address(part: &[u8]) -> Option<IpAddr> {
    let text = std::str::from_utf8(part).ok()?.trim();
    let host = if let Some(rest) = text.strip_prefix('[') {
        let (inner, after) = rest.split_once(']')?;
        let port_ok = after.is_empty()
            || after
                .strip_prefix(':')
                .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()));
        port_ok.then_some(inner)?
    } else if let Some((host, port)) = text.split_once(':')
        && !port.contains(':')
        && !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
    {
        host
    } else {
        text
    };
    let host = host
        .split_once('%')
        .map_or(host, |(address, _zone)| address);
    host.parse::<IpAddr>()
        .ok()
        .map(|address| address.to_canonical())
}

/// Whether `address` is in `network`; the two must be of the same family.
fn contains(network: &Cidr, address: IpAddr) -> bool {
    let (bits, base, candidate) = match (network.address, address.to_canonical()) {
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

/// Every line of the header joined with commas in the order they came, `None` without one.
fn forwarded_lines(headers: &HeaderMap, name: &HeaderName) -> Option<Vec<u8>> {
    let mut lines = headers.get_all(name).iter().peekable();
    lines.peek()?;
    Some(
        lines
            .map(HeaderValue::as_bytes)
            .collect::<Vec<_>>()
            .join(&b','),
    )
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
        let forwarded = forwarded_lines(request.headers(), &policy.header);
        let address = policy.resolve(peer, forwarded.as_deref());
        request.extensions_mut().insert(ClientAddress(address));
        if policy.is_own(address, peer, forwarded.is_some()) {
            request.extensions_mut().insert(OwnAddress(address));
        }
    }
    next.run(request).await
}

#[cfg(test)]
mod tests;
