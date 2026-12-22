//! What the secured Valkey servers of the stack refuse (story S14.16): a client without the
//! password of an ACL user, and a plain connection to a server that speaks TLS only.

use std::time::Duration;

use shared_domain::port::kv::{KeyValueError, KeyValueStore as _};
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
