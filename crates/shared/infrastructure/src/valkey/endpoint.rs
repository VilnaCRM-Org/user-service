//! Where the store connects: one server, or the master that Sentinel names.

use redis::aio::MultiplexedConnection;
use redis::sentinel::{SentinelClientBuilder, SentinelServerType};
use redis::{
    AsyncConnectionConfig, ConnectionAddr, IntoConnectionInfo as _, TlsCertificates, TlsMode,
};
use std::time::Duration;
use tokio::time::Instant;

/// The port Sentinel listens on when a node of `redis+sentinel://` names none.
const DEFAULT_SENTINEL_PORT: u16 = 26379;

/// The shortest limit of the client library for a step before the last connection. An attempt that
/// failed later than this waited for something in vain.
const SHORTEST_LIMIT: Duration = Duration::from_millis(500);

/// The scheme of a URL that is read over TLS.
const TLS_SCHEME: &str = "rediss";

/// The URL does not name a Valkey server or a Sentinel group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidValkeyUrl {
    /// The scheme is none of `redis`, `rediss`, `redis+sentinel` and `rediss+sentinel`.
    #[error("the scheme must be redis://, rediss://, redis+sentinel:// or rediss+sentinel://")]
    Scheme,
    /// A `redis://` or `rediss://` URL that the client cannot read.
    #[error("the URL does not name a server")]
    Server,
    /// A Sentinel URL without a node list, with a node that has no host or a bad port.
    #[error("the Sentinel URL needs host[:port] nodes separated by commas")]
    SentinelNodes,
    /// A Sentinel URL without the name of the monitored service, or with more.
    #[error("the Sentinel URL needs the service name as its only path segment")]
    SentinelService,
    /// A URL with the `#insecure` fragment, which the client reads as "do not verify the
    /// certificate of the server".
    #[error("the URL must not carry the #insecure fragment: the certificate is always verified")]
    Insecure,
}

/// A validated Valkey URL. Its `Debug` text never holds the credentials of the URL.
#[derive(Clone, PartialEq, Eq)]
pub enum ValkeyEndpoint {
    /// One server at a `redis://` or `rediss://` URL.
    Direct(String),
    /// The master of `service` as the Sentinel `nodes` (each a `redis://` or `rediss://` URL)
    /// report it.
    Sentinel {
        /// The Sentinel nodes.
        nodes: Vec<String>,
        /// The name of the monitored master.
        service: String,
    },
}

impl std::fmt::Debug for ValkeyEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Direct(url) => formatter
                .debug_tuple("Direct")
                .field(&redacted(url))
                .finish(),
            Self::Sentinel { nodes, service } => formatter
                .debug_struct("Sentinel")
                .field(
                    "nodes",
                    &nodes.iter().map(|node| redacted(node)).collect::<Vec<_>>(),
                )
                .field("service", service)
                .finish(),
        }
    }
}

/// `url` without the user and the password of its authority.
fn redacted(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => match rest.rsplit_once('@') {
            Some((_userinfo, host)) => format!("{scheme}://<redacted>@{host}"),
            None => url.to_owned(),
        },
        None => url.to_owned(),
    }
}

impl ValkeyEndpoint {
    /// Reads `redis://[user:password@]host[:port][/db]`, `rediss://…` (TLS),
    /// `redis+sentinel://[user:password@]host[:port],host[:port]/service` and `rediss+sentinel://`.
    /// The ACL user of the URL authenticates to the server (and to the Sentinels of a Sentinel URL).
    ///
    /// # Errors
    ///
    /// The [`InvalidValkeyUrl`] of the first part that is wrong.
    pub fn parse(url: &str) -> Result<Self, InvalidValkeyUrl> {
        if disables_verification(url) {
            return Err(InvalidValkeyUrl::Insecure);
        }
        if let Some(rest) = url.strip_prefix("redis+sentinel://") {
            return sentinel(rest, "redis");
        }
        if let Some(rest) = url.strip_prefix("rediss+sentinel://") {
            return sentinel(rest, TLS_SCHEME);
        }
        if url.starts_with("redis://") || url.starts_with("rediss://") {
            return if url.into_connection_info().is_ok() {
                Ok(Self::Direct(url.to_owned()))
            } else {
                Err(InvalidValkeyUrl::Server)
            };
        }
        Err(InvalidValkeyUrl::Scheme)
    }

    /// Whether the endpoint speaks TLS.
    #[must_use]
    pub fn is_tls(&self) -> bool {
        match self {
            Self::Direct(url) => is_tls_url(url),
            Self::Sentinel { nodes, .. } => nodes.first().is_some_and(|node| is_tls_url(node)),
        }
    }

    /// Opens a connection to the server, or to the master that Sentinel reports now. `ca` (PEM)
    /// replaces the trust store of the host for a TLS endpoint and is ignored for a plain one.
    /// `on_second_attempt` is called when a second attempt through Sentinel starts.
    pub(super) async fn connect(
        &self,
        ca: Option<&[u8]>,
        connect_timeout: Duration,
        command_timeout: Duration,
        on_second_attempt: impl FnOnce(),
    ) -> redis::RedisResult<MultiplexedConnection> {
        let config = AsyncConnectionConfig::new()
            .set_connection_timeout(Some(connect_timeout))
            .set_response_timeout(Some(command_timeout));
        match self {
            Self::Direct(url) => {
                direct_client(url, ca.filter(|_pem| self.is_tls()))?
                    .get_multiplexed_async_connection_with_config(&config)
                    .await
            }
            Self::Sentinel { nodes, service } => {
                let client = sentinel_client(
                    nodes,
                    service,
                    ca.filter(|_pem| self.is_tls()),
                    self.is_tls(),
                )?;
                master_of(client, &config, on_second_attempt).await
            }
        }
    }
}

/// Connects to the master that `client` names, and tries once more when that attempt ran into a limit.
///
/// The client of redis 1.8.5 applies `config` to the last connection only. It reaches the Sentinel
/// and checks the role of the master with the limits of the library (1 second to connect,
/// 500 milliseconds for an answer), and a lost DNS packet or TCP SYN is sent again only after
/// about 1 second. The second attempt runs inside the same connect timeout of the caller.
///
/// With several Sentinels the error is the one of the last node, which can be a refusal although
/// another node timed out. So the time that the attempt took counts too.
async fn master_of(
    mut client: redis::sentinel::SentinelClient,
    config: &AsyncConnectionConfig,
    on_second_attempt: impl FnOnce(),
) -> redis::RedisResult<MultiplexedConnection> {
    let started = Instant::now();
    match client.get_async_connection_with_config(config).await {
        Err(error) if error.is_timeout() || started.elapsed() >= SHORTEST_LIMIT => {
            on_second_attempt();
            client.get_async_connection_with_config(config).await
        }
        attempt => attempt,
    }
}

/// Whether the client would read `url` as a request to skip the verification of the certificate:
/// it does so for the fragment `insecure`.
fn disables_verification(url: &str) -> bool {
    url.split_once('#')
        .is_some_and(|(_address, fragment)| fragment.eq_ignore_ascii_case("insecure"))
}

fn is_tls_url(url: &str) -> bool {
    url.strip_prefix(TLS_SCHEME)
        .is_some_and(|rest| rest.starts_with("://"))
}

fn certificates(pem: &[u8]) -> TlsCertificates {
    TlsCertificates {
        client_tls: None,
        root_cert: Some(pem.to_vec()),
    }
}

fn direct_client(url: &str, ca: Option<&[u8]>) -> redis::RedisResult<redis::Client> {
    ca.map_or_else(
        || redis::Client::open(url),
        |pem| redis::Client::build_with_tls(url, certificates(pem)),
    )
}

/// A Sentinel client that reaches the Sentinels and the master it names, over TLS (verified against
/// `ca` or the trust store of the host) when `tls`, with the credentials of the node URLs for both.
fn sentinel_client(
    nodes: &[String],
    service: &str,
    ca: Option<&[u8]>,
    tls: bool,
) -> redis::RedisResult<redis::sentinel::SentinelClient> {
    let infos = nodes
        .iter()
        .map(|node| node.as_str().into_connection_info())
        .collect::<redis::RedisResult<Vec<_>>>()?;
    let username = infos
        .first()
        .and_then(|info| info.redis_settings().username())
        .map(str::to_owned);
    let password = infos
        .first()
        .and_then(|info| info.redis_settings().password())
        .map(str::to_owned);
    let addresses: Vec<ConnectionAddr> = infos.iter().map(|info| info.addr().clone()).collect();
    let mut builder = SentinelClientBuilder::new(addresses, service, SentinelServerType::Master)?;
    if tls {
        builder = builder
            .set_client_to_sentinel_tls_mode(TlsMode::Secure)
            .set_client_to_redis_tls_mode(TlsMode::Secure);
    }
    if let Some(username) = username {
        builder = builder
            .set_client_to_sentinel_username(&username)
            .set_client_to_redis_username(&username);
    }
    if let Some(password) = password {
        builder = builder
            .set_client_to_sentinel_password(&password)
            .set_client_to_redis_password(&password);
    }
    if let Some(pem) = ca {
        builder = builder
            .set_client_to_sentinel_certificates(certificates(pem))
            .set_client_to_redis_certificates(certificates(pem));
    }
    builder.build()
}

fn sentinel(rest: &str, scheme: &str) -> Result<ValkeyEndpoint, InvalidValkeyUrl> {
    let (authority, path) = rest
        .split_once('/')
        .ok_or(InvalidValkeyUrl::SentinelService)?;
    if path.is_empty() || path.contains('/') {
        return Err(InvalidValkeyUrl::SentinelService);
    }
    let (userinfo, hosts) = match authority.rsplit_once('@') {
        Some((userinfo, hosts)) if userinfo.contains(':') => (Some(userinfo), hosts),
        Some(_without_password) => return Err(InvalidValkeyUrl::SentinelNodes),
        None => (None, authority),
    };
    let nodes = hosts
        .split(',')
        .map(|text| node(scheme, userinfo, text))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ValkeyEndpoint::Sentinel {
        nodes,
        service: path.to_owned(),
    })
}

/// One `host[:port]` of the node list as a `scheme://` URL that carries the shared credentials.
fn node(scheme: &str, userinfo: Option<&str>, text: &str) -> Result<String, InvalidValkeyUrl> {
    let (host, port) = text
        .rsplit_once(':')
        .map_or((text, None), |(host, port)| (host, Some(port)));
    let port = port.map_or(Ok(DEFAULT_SENTINEL_PORT), str::parse::<u16>);
    match port {
        Ok(port) if !host.is_empty() && !host.contains(['@', '/', '?']) => {
            let credentials = userinfo.map_or_else(String::new, |userinfo| format!("{userinfo}@"));
            let url = format!("{scheme}://{credentials}{host}:{port}");
            if url.as_str().into_connection_info().is_err() {
                return Err(InvalidValkeyUrl::SentinelNodes);
            }
            Ok(url)
        }
        _ => Err(InvalidValkeyUrl::SentinelNodes),
    }
}

#[cfg(test)]
mod tests;
