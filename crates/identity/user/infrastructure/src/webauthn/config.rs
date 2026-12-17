//! The validated settings of the relying party: the rules of the PHP `PasskeyConfigurationFactory`,
//! `PasskeyAllowedOriginTransformer` and `PasskeyRpIdValidator`, with their messages.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

use url::Url;

/// The longest ceremony timeout, as in PHP.
const MAX_TIMEOUT: Duration = Duration::from_mins(10);
/// The longest challenge lifetime, as in PHP.
const MAX_CHALLENGE_TTL: Duration = Duration::from_mins(10);
/// The hosts that may use plain HTTP.
const LOCALHOST_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];
/// The public suffix list of PHP (`config/passkey/public_suffix_list.dat`).
const PUBLIC_SUFFIX_LIST: &str = include_str!("../../data/public_suffix_list.dat");

const NOT_A_BROWSER_ORIGIN: &str = "Passkey allowed origin must be a browser origin.";
const NOT_A_PUBLIC_HOST: &str = "Production passkey relying party ID must be a public host name.";
const NOT_A_HOST: &str = "Passkey relying party ID must be a host name.";

/// A setting that cannot be used; the text is the message of the PHP exception.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ConfigurationError(String);

fn invalid<T>(message: impl Into<String>) -> Result<T, ConfigurationError> {
    Err(ConfigurationError(message.into()))
}

/// The raw settings of the passkeys, as the environment gives them.
#[derive(Debug, Clone, Copy)]
pub struct PasskeySettings<'a> {
    /// `PASSKEY_RP_ID`.
    pub rp_id: &'a str,
    /// `PASSKEY_RP_NAME`.
    pub rp_name: &'a str,
    /// `PASSKEY_ALLOWED_ORIGINS`, one origin per item.
    pub allowed_origins: &'a [String],
    /// `PASSKEY_TIMEOUT_SECONDS`.
    pub timeout: Duration,
    /// `PASSKEY_CHALLENGE_TTL_SECONDS`.
    pub challenge_ttl: Duration,
    /// Whether `APP_ENV` is `prod`.
    pub production: bool,
}

/// The relying party and the lifetimes of a ceremony, validated and normalised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyConfiguration {
    rp_id: String,
    rp_name: String,
    allowed_origins: Vec<Url>,
    timeout: Duration,
    challenge_ttl: Duration,
}

impl PasskeyConfiguration {
    /// Validates the raw settings. `production` is `APP_ENV=prod`, which also requires HTTPS
    /// origins that belong to the relying party and a relying party id that is not a public
    /// suffix.
    ///
    /// # Errors
    ///
    /// [`ConfigurationError`] with the PHP message of the first setting that is wrong.
    pub fn create(settings: &PasskeySettings<'_>) -> Result<Self, ConfigurationError> {
        let PasskeySettings {
            rp_id,
            rp_name,
            allowed_origins,
            timeout,
            challenge_ttl,
            production,
        } = *settings;
        let rp_id = rp_id.trim();
        if rp_id.is_empty() {
            return invalid("Passkey relying party ID must be configured.");
        }
        assert_host_name(rp_id)?;
        if production {
            assert_public_host_name(&rp_id.to_ascii_lowercase())?;
        }
        if rp_name.trim().is_empty() {
            return invalid("Passkey relying party name must be configured.");
        }
        assert_within(timeout, MAX_TIMEOUT, "Passkey timeout")?;
        assert_within(challenge_ttl, MAX_CHALLENGE_TTL, "Passkey challenge TTL")?;
        let rp_id = rp_id.to_ascii_lowercase();
        Ok(Self {
            allowed_origins: normalise_origins(allowed_origins, production, &rp_id)?,
            rp_id,
            rp_name: rp_name.trim().to_owned(),
            timeout,
            challenge_ttl,
        })
    }

    /// The relying party id, lower-case.
    #[must_use]
    pub fn rp_id(&self) -> &str {
        &self.rp_id
    }

    /// The relying party name the authenticator shows.
    #[must_use]
    pub fn rp_name(&self) -> &str {
        &self.rp_name
    }

    /// The origins a ceremony may come from, normalised.
    #[must_use]
    pub fn allowed_origins(&self) -> &[Url] {
        &self.allowed_origins
    }

    /// How long the browser may take.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// How long a challenge stays valid.
    #[must_use]
    pub const fn challenge_ttl(&self) -> Duration {
        self.challenge_ttl
    }
}

fn assert_within(value: Duration, maximum: Duration, name: &str) -> Result<(), ConfigurationError> {
    if value.is_zero() {
        return invalid(format!("{name} must be greater than zero."));
    }
    if value > maximum {
        return invalid(format!(
            "{name} must not exceed {} seconds.",
            maximum.as_secs()
        ));
    }
    Ok(())
}

/// Whether `host` is a host name as PHP `FILTER_VALIDATE_DOMAIN` with `FILTER_FLAG_HOSTNAME`
/// reads it: dot-separated labels of at most 63 letters, digits and hyphens that neither start
/// nor end with a hyphen, at most 253 characters in all.
fn is_host_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn assert_host_name(rp_id: &str) -> Result<(), ConfigurationError> {
    if rp_id.starts_with('.')
        || rp_id.ends_with('.')
        || rp_id.parse::<IpAddr>().is_ok()
        || !is_host_name(rp_id)
    {
        return invalid(NOT_A_HOST);
    }
    Ok(())
}

/// The ASCII form of a host name from the public suffix list or the settings.
fn ascii_host(host: &str) -> Option<String> {
    url::Host::parse(host).ok().map(|host| host.to_string())
}

/// The rules of the public suffix list: exact names, wildcards (`*.name`) and exceptions
/// (`!name`).
struct SuffixRules {
    exact: HashSet<String>,
    wildcard: HashSet<String>,
    exception: HashSet<String>,
}

impl SuffixRules {
    fn load() -> Self {
        let mut rules = Self {
            exact: HashSet::new(),
            wildcard: HashSet::new(),
            exception: HashSet::new(),
        };
        for rule in PUBLIC_SUFFIX_LIST.lines().map(str::trim) {
            if rule.is_empty() || rule.starts_with("//") {
                continue;
            }
            if let Some(name) = rule.strip_prefix('!') {
                rules.exception.extend(ascii_host(name));
            } else if let Some(name) = rule.strip_prefix("*.") {
                rules.wildcard.extend(ascii_host(name));
            } else {
                rules.exact.extend(ascii_host(rule));
            }
        }
        rules
    }

    fn is_public_suffix(&self, host: &str) -> bool {
        if self.exception.contains(host) {
            return false;
        }
        self.exact.contains(host)
            || host
                .split_once('.')
                .is_some_and(|(_label, parent)| self.wildcard.contains(parent))
    }
}

/// A production relying party id must be a name below a public suffix, never a public suffix.
fn assert_public_host_name(rp_id: &str) -> Result<(), ConfigurationError> {
    let host = ascii_host(rp_id).unwrap_or_default();
    if !host.contains('.') || SuffixRules::load().is_public_suffix(&host) {
        return invalid(NOT_A_PUBLIC_HOST);
    }
    Ok(())
}

fn normalise_origins(
    origins: &[String],
    production: bool,
    rp_id: &str,
) -> Result<Vec<Url>, ConfigurationError> {
    let origins: Vec<&str> = origins
        .iter()
        .map(|origin| origin.trim())
        .filter(|origin| !origin.is_empty())
        .collect();
    if origins.is_empty() {
        return invalid("At least one passkey allowed origin must be configured.");
    }
    origins
        .into_iter()
        .map(|origin| {
            let normalised = normalise_origin(origin, production, rp_id)?;
            Url::parse(&normalised).or_else(|_error| invalid(NOT_A_BROWSER_ORIGIN))
        })
        .collect()
}

/// An origin as `scheme://host[:port]`, lower-case, with the explicit port kept as PHP keeps it.
fn normalise_origin(
    origin: &str,
    production: bool,
    rp_id: &str,
) -> Result<String, ConfigurationError> {
    if origin.contains('*') {
        return invalid("Passkey allowed origins cannot contain wildcards.");
    }
    let (scheme, host, port) = parse_browser_origin(origin)?;
    if production && scheme != "https" {
        return invalid("Production passkey allowed origins must use HTTPS.");
    }
    if scheme == "http" && !LOCALHOST_HOSTS.contains(&host.as_str()) {
        return invalid("HTTP passkey allowed origins are only allowed for localhost.");
    }
    if production && host != rp_id && !host.ends_with(&format!(".{rp_id}")) {
        return invalid(
            "Production passkey allowed origin host must match the relying party ID or subdomain.",
        );
    }
    let host = if host.parse::<Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host
    };
    Ok(format!(
        "{scheme}://{host}{}",
        port.map_or_else(String::new, |port| format!(":{port}"))
    ))
}

/// The scheme, the lower-case host and the explicit port of a browser origin.
fn parse_browser_origin(origin: &str) -> Result<(String, String, Option<u16>), ConfigurationError> {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return invalid(NOT_A_BROWSER_ORIGIN);
    };
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") || authority.contains(['/', '?', '#', '@']) {
        return invalid(NOT_A_BROWSER_ORIGIN);
    }
    let (host, port) = split_authority(authority)?;
    let host = host.to_ascii_lowercase();
    let supported = LOCALHOST_HOSTS.contains(&host.as_str())
        || host.parse::<IpAddr>().is_ok()
        || is_host_name(&host);
    if !supported {
        return invalid(NOT_A_BROWSER_ORIGIN);
    }
    Ok((scheme, host, port))
}

/// The host (without the brackets of an IPv6 address) and the port of an authority; an empty
/// port, as in `host:`, is no port.
fn split_authority(authority: &str) -> Result<(&str, Option<u16>), ConfigurationError> {
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        match bracketed.split_once(']') {
            Some((host, "")) => (host, None),
            Some((host, rest)) => match rest.strip_prefix(':') {
                Some(port) => (host, Some(port)),
                None => return invalid(NOT_A_BROWSER_ORIGIN),
            },
            None => return invalid(NOT_A_BROWSER_ORIGIN),
        }
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        (host, Some(port))
    } else {
        (authority, None)
    };
    match port {
        None | Some("") => Ok((host, None)),
        Some(port) => port
            .parse::<u16>()
            .map(|port| (host, Some(port)))
            .or_else(|_error| invalid(NOT_A_BROWSER_ORIGIN)),
    }
}

#[cfg(test)]
mod tests;
