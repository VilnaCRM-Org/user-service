use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use std::fs::OpenOptions;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::Clock as _;
use shared_infrastructure::clock::SystemClock;

use super::{run, target_host, worker_alive};
use crate::cli::HealthcheckArgs;

#[rstest]
#[case::absent(None, Some(IpAddr::V4(Ipv4Addr::LOCALHOST)))]
#[case::unspecified_v4(Some("0.0.0.0"), Some(IpAddr::V4(Ipv4Addr::LOCALHOST)))]
#[case::unspecified_v6(Some("::"), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)))]
#[case::loopback_v4(Some("127.0.0.1"), Some(IpAddr::V4(Ipv4Addr::LOCALHOST)))]
#[case::loopback_v6(Some("::1"), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)))]
#[case::specific_v4(Some("10.0.3.7"), Some(IpAddr::V4(Ipv4Addr::new(10, 0, 3, 7))))]
#[case::specific_v6(
    Some("2001:db8::7"),
    Some(IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 7)))
)]
#[case::not_an_address(Some("localhost"), None)]
#[case::empty(Some(""), None)]
fn the_probe_targets_the_address_the_service_listens_on(
    #[case] host: Option<&str>,
    #[case] expected: Option<IpAddr>,
) {
    assert_eq!(target_host(host), expected);
}

fn worker_args(file: Option<&PathBuf>, max_age: Option<&str>) -> HealthcheckArgs {
    HealthcheckArgs {
        port: None,
        host: None,
        worker: true,
        heartbeat_file: file.map(|path| path.to_string_lossy().into_owned()),
        heartbeat_max_age: max_age.map(str::to_owned),
    }
}

/// A heartbeat file that was touched `age` ago.
fn heartbeat_file(name: &str, age: Duration) -> PathBuf {
    let path = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let touched = SystemClock.now().checked_sub(age).unwrap();
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .unwrap()
        .set_modified(touched)
        .unwrap();
    path
}

#[rstest]
#[case::fresh(Duration::from_secs(5), Some("60"), true)]
#[case::just_inside_the_limit(Duration::from_secs(55), Some("60"), true)]
#[case::stale(Duration::from_secs(300), Some("60"), false)]
#[case::default_limit_fresh(Duration::from_secs(30), None, true)]
#[case::default_limit_stale(Duration::from_secs(90), None, false)]
#[case::limit_not_a_number(Duration::from_secs(1), Some("soon"), false)]
fn a_worker_is_alive_while_its_heartbeat_is_younger_than_the_limit(
    #[case] age: Duration,
    #[case] limit: Option<&str>,
    #[case] alive: bool,
) {
    let path = heartbeat_file("heartbeat-age", age);

    let verdict = worker_alive(&worker_args(Some(&path), limit), SystemClock.now());

    assert_eq!(verdict, alive);
    drop(std::fs::remove_file(path));
}

#[test]
fn a_missing_heartbeat_file_means_a_dead_worker() {
    let missing = std::env::temp_dir().join("heartbeat-that-never-existed");

    assert!(!worker_alive(
        &worker_args(Some(&missing), None),
        SystemTime::UNIX_EPOCH
    ));
}

#[test]
fn the_worker_probe_exits_with_the_status_of_the_heartbeat() {
    let fresh = heartbeat_file("heartbeat-run-fresh", Duration::from_secs(1));
    let stale = heartbeat_file("heartbeat-run-stale", Duration::from_hours(1));

    let alive = run(&worker_args(Some(&fresh), Some("60")));
    let dead = run(&worker_args(Some(&stale), Some("60")));

    assert_eq!(alive, ExitCode::SUCCESS);
    assert_eq!(dead, ExitCode::FAILURE);
    drop(std::fs::remove_file(fresh));
    drop(std::fs::remove_file(stale));
}
