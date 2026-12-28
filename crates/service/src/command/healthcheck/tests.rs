use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, SystemTime};

use crate::cli::HealthcheckArgs;
use rstest::rstest;

use super::{target_host, worker_alive};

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

fn worker_args(file: &std::path::Path, max_age: Option<&str>) -> HealthcheckArgs {
    HealthcheckArgs {
        port: None,
        host: None,
        worker: true,
        heartbeat_file: file.to_str().map(str::to_owned),
        heartbeat_max_age: max_age.map(str::to_owned),
    }
}

#[rstest]
#[case::default_limit(None, Duration::from_secs(60), true)]
#[case::too_old_for_the_default(None, Duration::from_secs(61), false)]
#[case::own_limit(Some("5"), Duration::from_secs(6), false)]
#[case::unreadable_limit(Some("soon"), Duration::ZERO, false)]
fn a_worker_is_alive_while_its_heartbeat_is_fresh(
    #[case] max_age: Option<&str>,
    #[case] age: Duration,
    #[case] alive: bool,
) {
    let file = std::env::current_exe().unwrap();
    let touched = file.metadata().unwrap().modified().unwrap();
    let now = touched.checked_add(age).unwrap();

    assert_eq!(worker_alive(&worker_args(&file, max_age), now), alive);
}

#[test]
fn a_worker_without_a_heartbeat_file_is_not_alive() {
    let missing = std::path::Path::new("/nonexistent/heartbeat");

    assert!(!worker_alive(
        &worker_args(missing, None),
        SystemTime::UNIX_EPOCH
    ));
}
