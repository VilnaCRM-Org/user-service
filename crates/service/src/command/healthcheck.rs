//! `service healthcheck`: requests `/ping` on the address the service listens on (the loopback
//! interface when it listens on every interface), with no dependency access.

use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use shared_domain::Clock as _;
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat;

use crate::cli::HealthcheckArgs;

/// Connect, write and read timeout of the probe.
const TIMEOUT: Duration = Duration::from_secs(2);

/// Port probed when neither `--port` nor `APP_PORT` is given.
const DEFAULT_PORT: u16 = 8081;

/// Heartbeat file probed when neither `--heartbeat-file` nor `WORKER_HEARTBEAT_FILE` is given
/// (the default of the variable).
const DEFAULT_HEARTBEAT_FILE: &str = "/tmp/user-service-worker.heartbeat";

/// Seconds of the age limit when neither `--heartbeat-max-age` nor
/// `WORKER_HEARTBEAT_MAX_AGE_SECONDS` is given (the default of the variable).
const DEFAULT_HEARTBEAT_MAX_AGE_SECONDS: u64 = 60;

/// Sends `GET /ping` over a plain TCP connection and reports whether the status line is 200.
#[expect(
    clippy::disallowed_methods,
    reason = "the liveness probe owns this loopback connection"
)]
fn probe(address: SocketAddr) -> std::io::Result<bool> {
    let mut stream = TcpStream::connect_timeout(&address, TIMEOUT)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(b"GET /ping HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response.starts_with("HTTP/1.1 200"))
}

/// The address to probe for the configured `APP_HOST`: the loopback address when the variable is
/// absent or names an unspecified address (`0.0.0.0` or `::` accept connections on the loopback
/// interface of their family), the address itself otherwise. `None` when it is not an IP address.
fn target_host(host: Option<&str>) -> Option<IpAddr> {
    let Some(text) = host else {
        return Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
    };
    let address = text.parse::<IpAddr>().ok()?;
    if !address.is_unspecified() {
        return Some(address);
    }
    Some(if address.is_ipv4() {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    })
}

/// Whether the heartbeat file of a worker was touched within the limit, as of `now`. An age limit
/// that is not a number of seconds fails the probe.
fn worker_alive(args: &HealthcheckArgs, now: SystemTime) -> bool {
    let path = args
        .heartbeat_file
        .as_deref()
        .unwrap_or(DEFAULT_HEARTBEAT_FILE);
    let seconds = args
        .heartbeat_max_age
        .as_deref()
        .map_or(Some(DEFAULT_HEARTBEAT_MAX_AGE_SECONDS), |text| {
            text.parse().ok()
        });
    seconds.is_some_and(|seconds| {
        heartbeat::is_alive(Path::new(path), Duration::from_secs(seconds), now)
    })
}

/// Requests `/ping` on the address the service listens on and the port.
///
/// The address is `--host` / `APP_HOST` (loopback by default). The exit status is 0 when the
/// answer is 200 and 1 otherwise, including an unparsable host or port, a refused connection and a
/// timeout. Prints nothing.
///
/// With `--worker` it probes no socket: the status is 0 when the heartbeat file of the worker was
/// touched within `--heartbeat-max-age` seconds, and 1 when it is older, missing or the limit is
/// not a number.
pub fn run(args: &HealthcheckArgs) -> ExitCode {
    if args.worker {
        return if worker_alive(args, SystemClock.now()) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let port = args
        .port
        .as_deref()
        .map_or(Some(DEFAULT_PORT), |text| text.parse().ok());
    let host = target_host(args.host.as_deref());
    match port
        .zip(host)
        .map(|(port, host)| probe(SocketAddr::new(host, port)))
    {
        Some(Ok(true)) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests;
