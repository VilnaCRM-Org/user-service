use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_application::rate_limit::InMemoryBuckets;
use shared_domain::port::kv::KeyValueStore as _;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore as _};
use shared_infrastructure::rate_limit::storage_key;
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore};

#[expect(
    clippy::disallowed_methods,
    reason = "the test stack is described by the environment"
)]
fn valkey() -> ValkeyStore {
    let url = std::env::var("VALKEY_URL").unwrap_or_else(|_| panic!("VALKEY_URL is not set"));
    ValkeyStore::new(ValkeySettings {
        url,
        connect_timeout: Duration::from_secs(5),
        command_timeout: Duration::from_secs(5),
        retry_after: Duration::from_secs(1),
        ca_pem: None,
    })
    .unwrap()
}

fn at(seconds: f64) -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_secs_f64(seconds))
        .unwrap()
}

/// The Lua script of Valkey and the Rust algorithm of the in-memory store answer alike, for
/// bursts, refills by fractions of an interval, a clock that goes back and a long pause.
#[tokio::test]
async fn the_script_and_the_reference_algorithm_agree() {
    let key = "it:rate:parity";
    let valkey = valkey();
    valkey.delete(&storage_key(key)).await.unwrap();
    let memory = InMemoryBuckets::new();
    let spec = BucketSpec {
        max_requests: 3,
        interval: Duration::from_secs(10),
    };
    let times = [
        1_000.0, 1_000.0, 1_000.0, 1_000.0, 1_000.5, 1_003.4, 1_003.4, 1_003.5, 1_010.0, 990.0,
        1_010.0, 1_011.0, 1_020.0, 1_020.0, 1_020.0, 1_020.0, 1_020.0, 9_999.0, 9_999.0, 9_999.0,
        9_999.0, 9_999.1,
    ];

    for time in times {
        let expected = memory.consume(key, spec, at(time)).await.unwrap();
        let found = valkey.consume(key, spec, at(time)).await.unwrap();
        match (expected, found) {
            (Consumption::Accepted, Consumption::Accepted) => {}
            (
                Consumption::Rejected {
                    retry_after: wanted,
                },
                Consumption::Rejected { retry_after: got },
            ) => {
                let gap = wanted.abs_diff(got);
                assert!(
                    gap <= Duration::from_millis(2),
                    "at {time}: {wanted:?} vs {got:?}"
                );
            }
            (wanted, got) => panic!("at {time}: {wanted:?} vs {got:?}"),
        }
    }
}
