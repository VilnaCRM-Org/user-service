//! What the secured Valkey servers of the stack refuse (story S14.16): a client without the
//! password of an ACL user, and a plain connection to a server that speaks TLS only.

use std::time::{Duration, UNIX_EPOCH};

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore as _};
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore as _};
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore};

use super::support::{valkey_acl_addr, valkey_settings, valkey_tls_addr};

const KEY: &str = "it:valkey:secured";
const MINUTE: Duration = Duration::from_secs(60);

fn store(url: String) -> ValkeyStore {
    ValkeyStore::new(ValkeySettings {
        url,
        ..valkey_settings()
    })
    .unwrap()
}

/// What the server answers to a `PING` over a connection to `url` of the client library.
async fn ping(url: &str) -> redis::RedisResult<String> {
    let client = redis::Client::open(url)?;
    let mut connection = client.get_multiplexed_async_connection().await?;
    redis::cmd("PING").query_async(&mut connection).await
}

#[tokio::test]
async fn a_server_with_acl_refuses_a_client_without_the_password_of_a_user() {
    let addr = valkey_acl_addr();

    for url in [
        format!("redis://{addr}/0"),
        format!("redis://app:wrong-password@{addr}/0"),
    ] {
        let written = store(url.clone()).set(KEY, "1", MINUTE).await;
        assert!(
            matches!(written, Err(KeyValueError::Unavailable { .. })),
            "{written:?}"
        );
        let refused = ping(&url).await.unwrap_err().to_string();
        assert!(
            refused.contains("NOAUTH")
                || refused.contains("WRONGPASS")
                || refused.contains("uthentication"),
            "{refused}"
        );
    }
}

#[tokio::test]
async fn a_server_with_acl_serves_the_user_with_its_password() {
    let store = store(format!(
        "redis://app:local-dev-only@{}/0",
        valkey_acl_addr()
    ));

    store.set(KEY, "1", MINUTE).await.unwrap();

    assert_eq!(store.get(KEY).await.unwrap().as_deref(), Some("1"));
}

/// The user `user-service` of the stack has the rights that the platform is asked for (docs/platform.md): the
/// keys below `us:` and the listed commands. Every operation of the store works with them.
#[tokio::test]
async fn the_least_privileged_user_can_do_everything_that_the_store_does() {
    let store = store(format!(
        "redis://user-service:local-dev-only@{}/0",
        valkey_acl_addr()
    ));
    let key = "it:valkey:privileges";
    let lock = "it:valkey:privileges:lock";
    let limits = FailureLimits {
        max_attempts: 1,
        window: MINUTE,
        lock_ttl: MINUTE,
    };
    let bucket = BucketSpec {
        max_requests: 5,
        interval: MINUTE,
    };
    store
        .delete_many(&[key.to_owned(), lock.to_owned()])
        .await
        .unwrap();

    assert_eq!(
        store
            .increment_with_window(key, MINUTE)
            .await
            .unwrap()
            .count,
        1
    );
    assert!(store.expires_in(key).await.unwrap().is_some());
    assert!(store.delete(key).await.unwrap());
    assert!(store.set_if_absent(key, "1", MINUTE).await.unwrap());
    assert_eq!(
        store.get_and_delete(key).await.unwrap().as_deref(),
        Some("1")
    );
    assert!(store.count_failure(key, lock, limits).await.unwrap());
    assert_eq!(
        store.consume(key, bucket, UNIX_EPOCH).await,
        Ok(Consumption::Accepted)
    );
}

#[tokio::test]
async fn the_least_privileged_user_reaches_no_key_of_another_service() {
    let client = redis::Client::open(format!(
        "redis://user-service:local-dev-only@{}/0",
        valkey_acl_addr()
    ))
    .unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();

    let refused = redis::cmd("GET")
        .arg("cs:it:foreign")
        .query_async::<Option<String>>(&mut connection)
        .await
        .unwrap_err();

    assert_eq!(refused.code(), Some("NOPERM"));
}

#[tokio::test]
async fn a_server_that_speaks_tls_only_refuses_a_plain_connection() {
    let addr = valkey_tls_addr();
    // Something listens on the port, so what follows is a refusal of the protocol and not an
    // absent server.
    let refused = ping(&format!("redis://{addr}/0")).await.unwrap_err();
    assert!(!refused.is_connection_refusal(), "{refused}");
    let written = store(format!("redis://{addr}/0"))
        .set(KEY, "1", MINUTE)
        .await;
    assert!(
        matches!(written, Err(KeyValueError::Unavailable { .. })),
        "{written:?}"
    );
}
