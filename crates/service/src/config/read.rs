//! Reading, defaulting and parsing of one variable, and the collector of the problems of a
//! configuration.
//!
//! Every parser returns a reason that names what is wrong and never contains the value, so a
//! secret that is malformed is not echoed.

use axum::http::uri::Authority;
use std::fmt::{self, Display};
use std::net::IpAddr;
use std::ops::RangeInclusive;
use std::str::FromStr;
use std::time::Duration;

use axum::http::{HeaderName, Uri};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use shared_infrastructure::valkey::ValkeyEndpoint;

use super::ConfigProblem;
use super::catalogue::{self, Fallback, Raw};

/// The outcome of parsing one variable: the value, or the reason it is rejected.
pub type Parsed<T> = Result<T, String>;

const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 3_600;
const SECONDS_PER_DAY: u64 = 86_400;

/// A value that must never be printed: its debug form hides it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps the value.
    #[must_use]
    pub fn new<V: Into<String>>(value: V) -> Self {
        Self(value.into())
    }

    /// The value, for the code that needs it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether the value is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// An IP network such as `10.0.0.0/8`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    /// A host address of the network.
    pub address: IpAddr,
    /// The number of leading bits that identify the network.
    pub prefix: u8,
}

/// One limiter of the in-app rate limiter: how many requests per interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    /// Requests allowed per interval.
    pub max_requests: u32,
    /// The length of the interval.
    pub interval: Duration,
}

/// Gathers the problems of all variables.
#[derive(Debug, Default)]
pub struct Collector {
    pub(super) problems: Vec<ConfigProblem>,
}

impl Collector {
    /// Records the reason of a failure under the variable and returns the value of a success.
    pub fn collect<T>(&mut self, variable: &'static str, outcome: Parsed<T>) -> Option<T> {
        outcome
            .map_err(|reason| self.problems.push(ConfigProblem { variable, reason }))
            .ok()
    }

    /// Reads the variable (its default when it is unset or blank) and parses it.
    pub fn read<T, P: FnOnce(&str) -> Parsed<T>>(
        &mut self,
        args: &dyn Raw,
        name: &'static str,
        parse: P,
    ) -> Option<T> {
        let outcome = resolve(args, name).and_then(parse);
        self.collect(name, outcome)
    }

    /// Records a problem found by a rule that relates several variables.
    pub fn reject<R: Into<String>>(&mut self, variable: &'static str, reason: R) {
        self.problems.push(ConfigProblem {
            variable,
            reason: reason.into(),
        });
    }
}

/// The text of the variable: what the environment set, else the default of the catalogue.
fn resolve<'a>(args: &'a dyn Raw, name: &str) -> Parsed<&'a str> {
    args.raw(name)
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| default_of(name), Ok)
}

/// The default text of a variable of the catalogue.
fn default_of(name: &str) -> Parsed<&'static str> {
    match catalogue::find(name).map(|variable| variable.default) {
        Some(Fallback::Value(text)) => Ok(text),
        None => Err("is required".to_owned()),
    }
}

/// Any text, possibly empty.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
#[expect(
    clippy::unnecessary_wraps,
    reason = "every parser has the signature that `Collector::read` takes"
)]
pub fn text(value: &str) -> Parsed<String> {
    Ok(value.to_owned())
}

/// Any text that is not empty.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn non_empty(value: &str) -> Parsed<String> {
    if value.trim().is_empty() {
        Err("must not be empty".to_owned())
    } else {
        Ok(value.to_owned())
    }
}

/// A secret, possibly empty (the production rule rejects an empty one).
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
#[expect(
    clippy::unnecessary_wraps,
    reason = "every parser has the signature that `Collector::read` takes"
)]
pub fn secret(value: &str) -> Parsed<Secret> {
    Ok(Secret::new(value))
}

/// `true`, `false`, `1` or `0`.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn flag(value: &str) -> Parsed<bool> {
    match value {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err("must be true, false, 1 or 0".to_owned()),
    }
}

/// An integer inside the bounds.
pub fn int<T>(bounds: RangeInclusive<T>) -> impl FnOnce(&str) -> Parsed<T>
where
    T: FromStr + PartialOrd + Display,
{
    move |value| {
        let reason = format!(
            "must be an integer from {} to {}",
            bounds.start(),
            bounds.end()
        );
        let parsed = value.parse::<T>().map_err(|_error| reason.clone())?;
        if bounds.contains(&parsed) {
            Ok(parsed)
        } else {
            Err(reason)
        }
    }
}

/// A whole number of seconds inside the bounds.
pub fn seconds(bounds: RangeInclusive<u64>) -> impl FnOnce(&str) -> Parsed<Duration> {
    let parse = int(bounds);
    move |value| parse(value).map(Duration::from_secs)
}

/// A whole number of hours inside the bounds.
pub fn hours(bounds: RangeInclusive<u64>) -> impl FnOnce(&str) -> Parsed<Duration> {
    let parse = int(bounds);
    move |value| {
        parse(value).map(|hours| Duration::from_secs(hours.saturating_mul(SECONDS_PER_HOUR)))
    }
}

/// A whole number of milliseconds inside the bounds.
pub fn millis(bounds: RangeInclusive<u64>) -> impl FnOnce(&str) -> Parsed<Duration> {
    let parse = int(bounds);
    move |value| parse(value).map(Duration::from_millis)
}

/// A duration in the `humantime` syntax, such as `500ms`, `2s` or `1m`.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn humantime(value: &str) -> Parsed<Duration> {
    humantime::parse_duration(value)
        .map_err(|_error| "must be a duration such as 500ms, 2s or 1m".to_owned())
}

/// An ISO 8601 duration made of days, weeks, months (30 days), years (365 days), hours, minutes and
/// seconds, such as `PT1H`, `PT10M` or `P1M`.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn iso_duration(value: &str) -> Parsed<Duration> {
    let reason = "must be an ISO 8601 duration such as PT1H or P1M".to_owned();
    let body = value.strip_prefix('P').ok_or_else(|| reason.clone())?;
    let (date, time) = body.split_once('T').unwrap_or((body, ""));
    let seconds = iso_part(
        date,
        &[
            ('Y', 365 * SECONDS_PER_DAY),
            ('M', 30 * SECONDS_PER_DAY),
            ('W', 7 * SECONDS_PER_DAY),
            ('D', SECONDS_PER_DAY),
        ],
    )
    .zip(iso_part(
        time,
        &[('H', SECONDS_PER_HOUR), ('M', SECONDS_PER_MINUTE), ('S', 1)],
    ))
    .and_then(|(date, time)| date.checked_add(time))
    .filter(|total| *total > 0)
    .ok_or(reason)?;
    Ok(Duration::from_secs(seconds))
}

/// The seconds of a run of `<number><unit>` parts whose units come in the given order.
fn iso_part(part: &str, units: &[(char, u64)]) -> Option<u64> {
    let mut rest = part;
    let mut total = 0_u64;
    for (unit, seconds) in units {
        if let Some((number, after)) = rest.split_once(*unit) {
            let count = number.parse::<u64>().ok()?;
            total = total.checked_add(count.checked_mul(*seconds)?)?;
            rest = after;
        }
    }
    rest.is_empty().then_some(total)
}

/// An interval written the way PHP wrote it: `<n> <unit>` with the unit `second`, `minute`,
/// `hour` or `day`, singular or plural.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn interval(value: &str) -> Parsed<Duration> {
    let reason = "must be an interval such as \"1 minute\" or \"2 hours\"".to_owned();
    let (count, unit) = value.trim().split_once(' ').ok_or_else(|| reason.clone())?;
    let count = count.parse::<u64>().map_err(|_error| reason.clone())?;
    let seconds = match unit.trim().trim_end_matches('s') {
        "second" => 1,
        "minute" => SECONDS_PER_MINUTE,
        "hour" => SECONDS_PER_HOUR,
        "day" => SECONDS_PER_DAY,
        _ => return Err(reason),
    };
    count
        .checked_mul(seconds)
        .filter(|total| *total > 0)
        .map(Duration::from_secs)
        .ok_or(reason)
}

/// An `http://` or `https://` URL with a host and, when present, a valid port.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn http_url(value: &str) -> Parsed<String> {
    let valid = Uri::from_str(value).is_ok_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.authority().is_some_and(has_host_and_valid_port)
    });
    if valid {
        Ok(value.to_owned())
    } else {
        Err("must be an http:// or https:// URL".to_owned())
    }
}

/// `http::Uri` checks the port only when it is read, so the authority (after the optional user
/// information) must be the host alone, or the host followed by `:` and a port from 0 to 65535.
fn has_host_and_valid_port(authority: &Authority) -> bool {
    let text = authority.as_str();
    let address = text.rsplit_once('@').map_or(text, |(_, after)| after);
    let host = authority.host();
    !host.is_empty() && address.strip_prefix(host).is_some_and(is_empty_or_port)
}

/// The text after the host: nothing, or `:` followed by ASCII digits only that fit a `u16`.
fn is_empty_or_port(rest: &str) -> bool {
    rest.is_empty()
        || rest.strip_prefix(':').is_some_and(|digits| {
            digits.bytes().all(|byte| byte.is_ascii_digit()) && digits.parse::<u16>().is_ok()
        })
}

/// A `redis://` or `rediss://` URL with a host (Valkey speaks the Redis protocol).
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn valkey_url(value: &str) -> Parsed<String> {
    let sentinel = value
        .split_once("://")
        .is_some_and(|(scheme, _rest)| scheme.ends_with("+sentinel"));
    if sentinel {
        return ValkeyEndpoint::parse(value)
            .map(|_endpoint| value.to_owned())
            .map_err(|error| error.to_string());
    }
    let valid = Uri::from_str(value).is_ok_and(|uri| {
        matches!(uri.scheme_str(), Some("redis" | "rediss"))
            && uri.authority().is_some_and(has_host_and_valid_port)
    });
    if valid {
        Ok(value.to_owned())
    } else {
        Err("must be a redis://, rediss://, redis+sentinel:// or rediss+sentinel:// URL".to_owned())
    }
}

/// The full SHA of a commit in lower case, or nothing.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn commit_sha(value: &str) -> Parsed<String> {
    let hexadecimal = |byte: u8| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f');
    if value.is_empty() || (value.len() == 40 && value.bytes().all(hexadecimal)) {
        Ok(value.to_owned())
    } else {
        Err("must be a full commit SHA of 40 lower-case hexadecimal digits".to_owned())
    }
}

/// Whether `pem` holds at least one certificate and only whole ones: a file that was cut off would
/// otherwise be found by the first connection.
fn holds_certificates(pem: &str) -> bool {
    let mut blocks = pem.split("-----BEGIN CERTIFICATE-----").skip(1).peekable();
    blocks.peek().is_some()
        && blocks.all(|block| {
            block
                .split_once("-----END CERTIFICATE-----")
                .and_then(|(body, _after)| {
                    let text: String = body.split_whitespace().collect();
                    STANDARD.decode(text).ok()
                })
                .is_some_and(|der| is_whole_sequence(&der))
        })
}

/// Whether `der` is one ASN.1 sequence of the length that it names, as a certificate is.
fn is_whole_sequence(der: &[u8]) -> bool {
    match der {
        [0x30, 0x82, high, low, content @ ..] => {
            content.len() == usize::from(u16::from_be_bytes([*high, *low]))
        }
        _ => false,
    }
}

/// The content of the PEM file `path` of a private certificate authority, or nothing when `path` is
/// empty. Read at the start, so that a missing mount stops the service and not its first request.
///
/// # Errors
///
/// `variable` and the reason, without the path, when the file holds no certificate or a damaged one.
pub fn ca_file(
    variable: &'static str,
    path: &str,
) -> Result<Option<Vec<u8>>, (&'static str, String)> {
    if path.is_empty() {
        return Ok(None);
    }
    std::fs::read_to_string(path)
        .ok()
        .filter(|pem| holds_certificates(pem))
        .map(|pem| Some(pem.into_bytes()))
        .ok_or_else(|| {
            (
                variable,
                "must name a readable PEM file with a certificate".to_owned(),
            )
        })
}

/// An absolute URL path such as `/settings`.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn path(value: &str) -> Parsed<String> {
    if value.starts_with('/') && !value.contains(['?', '#', ' ']) {
        Ok(value.to_owned())
    } else {
        Err("must be an absolute path such as /settings".to_owned())
    }
}

/// An `http://` or `https://` URL, or nothing.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn optional_http_url(value: &str) -> Parsed<Option<String>> {
    if value.is_empty() {
        Ok(None)
    } else {
        http_url(value).map(Some)
    }
}

/// A web origin: a scheme, a host and an optional port, with no path, query or fragment.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn origin(value: &str) -> Parsed<String> {
    let (scheme, rest) = value
        .split_once("://")
        .ok_or_else(|| "must be an origin such as https://example.com".to_owned())?;
    let plain = matches!(scheme, "http" | "https")
        && !rest.contains(['/', '?', '#'])
        && http_url(value).is_ok();
    if plain {
        Ok(value.to_owned())
    } else {
        Err("must be an origin such as https://example.com, with no path".to_owned())
    }
}

/// A comma-separated list of origins.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn origins(value: &str) -> Parsed<Vec<String>> {
    list(value)
        .iter()
        .map(|item| origin(item))
        .collect::<Parsed<Vec<_>>>()
}

/// The non-empty items of a comma-separated list, trimmed.
#[must_use]
pub fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A comma-separated list of IP networks.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn cidrs(value: &str) -> Parsed<Vec<Cidr>> {
    list(value)
        .iter()
        .map(|item| cidr(item))
        .collect::<Parsed<Vec<_>>>()
}

fn cidr(value: &str) -> Parsed<Cidr> {
    let reason = "must be a comma-separated list of CIDR networks such as 10.0.0.0/8".to_owned();
    let (address, prefix) = value.split_once('/').ok_or_else(|| reason.clone())?;
    let address = address.parse::<IpAddr>().map_err(|_error| reason.clone())?;
    let longest = if address.is_ipv4() { 32 } else { 128 };
    let prefix = prefix
        .parse::<u8>()
        .ok()
        .filter(|prefix| *prefix <= longest)
        .ok_or(reason)?;
    Ok(Cidr { address, prefix })
}

/// A header name.
///
/// # Errors
///
/// Returns the reason the value is not valid, without the value.
pub fn header_name(value: &str) -> Parsed<String> {
    HeaderName::from_str(value)
        .map(|name| name.as_str().to_owned())
        .map_err(|_error| "must be an HTTP header name".to_owned())
}

/// One of the listed words.
pub fn one_of(words: &'static [&'static str]) -> impl FnOnce(&str) -> Parsed<String> {
    move |value| {
        if words.contains(&value) {
            Ok(value.to_owned())
        } else {
            Err(format!("must be one of {}", words.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests;
