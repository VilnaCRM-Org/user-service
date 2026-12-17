//! Matching a requested redirect URI against the registered ones.
//!
//! The rule is League's `RedirectUriValidator`: an exact match, except that a loopback URI (`http://127.0.0.1` or
//! `http://[::1]`) may differ from the registered one in its port (RFC 8252 section 7.3).

use oauth_domain::client::RedirectUri;

/// The parts of a URI that matter for the loopback rule.
struct Parts<'a> {
    scheme: &'a str,
    userinfo: &'a str,
    host: &'a str,
    rest: &'a str,
}

impl<'a> Parts<'a> {
    fn parse(uri: &'a str) -> Option<Self> {
        let (scheme, after) = uri.split_once("://")?;
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let (authority, rest) = after.split_at_checked(end)?;
        let (userinfo, host_and_port) = authority
            .rsplit_once('@')
            .map_or(("", authority), |(userinfo, host)| (userinfo, host));
        let host = if host_and_port.starts_with('[') {
            let close = host_and_port.find(']')?;
            host_and_port.get(..=close)?
        } else {
            host_and_port
                .split_once(':')
                .map_or(host_and_port, |(host, _port)| host)
        };
        Some(Self {
            scheme,
            userinfo,
            host,
            rest,
        })
    }

    fn is_loopback(&self) -> bool {
        self.scheme.eq_ignore_ascii_case("http")
            && (self.host == "127.0.0.1" || self.host == "[::1]")
    }

    /// The URI without its port.
    fn without_port(&self) -> String {
        let at = if self.userinfo.is_empty() { "" } else { "@" };
        format!(
            "{}://{}{at}{}{}",
            self.scheme.to_ascii_lowercase(),
            self.userinfo,
            self.host.to_ascii_lowercase(),
            self.rest
        )
    }
}

/// Whether `requested` is one of the `registered` URIs.
#[must_use]
pub fn is_registered(requested: &str, registered: &[RedirectUri]) -> bool {
    let loopback = Parts::parse(requested).filter(Parts::is_loopback);
    loopback.map_or_else(
        || registered.iter().any(|uri| uri.as_str() == requested),
        |parts| {
            let wanted = parts.without_port();
            registered.iter().any(|uri| {
                Parts::parse(uri.as_str()).is_some_and(|known| known.without_port() == wanted)
            })
        },
    )
}

#[cfg(test)]
mod tests;
