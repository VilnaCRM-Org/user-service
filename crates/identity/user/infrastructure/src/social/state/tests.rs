use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::port::kv::KeyValueStore as _;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use user_domain::social::{
    FlowState, FlowStateStore as _, LinkContext, STATE_TTL, SocialFlowError, SocialProvider,
};

use super::{KEY_PREFIX, KeyValueFlowStateStore, key};

/// 2026-12-17T10:00:00Z.
fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(499_306))
        .unwrap()
}

struct Fixture {
    clock: Arc<FakeClock>,
    kv: Arc<FakeKeyValueStore>,
    store: KeyValueFlowStateStore,
}

fn fixture() -> Fixture {
    let clock = Arc::new(FakeClock::at(start()));
    let kv = Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock)));
    let store = KeyValueFlowStateStore::new(Arc::<FakeKeyValueStore>::clone(&kv));
    Fixture { clock, kv, store }
}

fn flow(link: Option<LinkContext>) -> FlowState {
    FlowState {
        provider: SocialProvider::Github,
        code_verifier: "a".repeat(64),
        flow_binding_hash: "b".repeat(64),
        redirect_uri: "https://api.example.com/api/auth/social/github/callback".to_owned(),
        created_at: start(),
        link,
    }
}

fn link() -> LinkContext {
    LinkContext {
        user_id: "user-1".to_owned(),
        session_id: "session-1".to_owned(),
    }
}

#[tokio::test]
async fn a_saved_state_is_consumed_once_with_everything_it_held() {
    let f = fixture();
    f.store.save("s1", &flow(None), STATE_TTL).await.unwrap();

    assert_eq!(f.store.consume("s1").await, Ok(Some(flow(None))));
    assert_eq!(f.store.consume("s1").await, Ok(None));
}

#[tokio::test]
async fn a_link_flow_keeps_its_user_and_session() {
    let f = fixture();
    f.store
        .save("s2", &flow(Some(link())), STATE_TTL)
        .await
        .unwrap();

    assert_eq!(f.store.consume("s2").await, Ok(Some(flow(Some(link())))));
}

#[tokio::test]
async fn the_key_and_the_document_are_those_of_the_php_service() {
    let f = fixture();
    f.store
        .save("abc", &flow(Some(link())), STATE_TTL)
        .await
        .unwrap();

    assert_eq!(key("abc"), "oauth_state:abc");
    assert_eq!(KEY_PREFIX, "oauth_state:");
    let raw = f.kv.get("oauth_state:abc").await.unwrap().unwrap();
    let document: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(document["provider"], "github");
    assert_eq!(document["codeVerifier"], "a".repeat(64));
    assert_eq!(document["flowBindingHash"], "b".repeat(64));
    assert_eq!(document["createdAt"], "2026-12-17T10:00:00+00:00");
    assert_eq!(document["linkUserId"], "user-1");
    assert_eq!(document["linkSessionId"], "session-1");
    let without_link = KeyValueFlowStateStore::new(Arc::<FakeKeyValueStore>::clone(&f.kv));
    without_link
        .save("plain", &flow(None), STATE_TTL)
        .await
        .unwrap();
    let raw = f.kv.get("oauth_state:plain").await.unwrap().unwrap();
    let document: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert!(document["linkUserId"].is_null());
    assert!(document["linkSessionId"].is_null());
}

#[tokio::test]
async fn a_state_lives_for_its_ttl_and_not_longer() {
    let f = fixture();
    f.store.save("s3", &flow(None), STATE_TTL).await.unwrap();
    f.store.save("s4", &flow(None), STATE_TTL).await.unwrap();

    f.clock.advance(Duration::from_secs(599));
    assert!(f.store.consume("s3").await.unwrap().is_some());
    f.clock.advance(Duration::from_secs(2));
    assert_eq!(f.store.consume("s4").await, Ok(None));
}

#[tokio::test]
async fn a_document_the_php_service_wrote_is_read() {
    let f = fixture();
    let php = r#"{"provider":"google","codeVerifier":"v","flowBindingHash":"h","redirectUri":"https://x/cb","createdAt":"2026-12-17T10:00:00+02:00","linkUserId":null,"linkSessionId":null}"#;
    f.kv.set("oauth_state:php", php, STATE_TTL).await.unwrap();

    let read = f.store.consume("php").await.unwrap().unwrap();
    assert_eq!(read.provider, SocialProvider::Google);
    assert_eq!(read.code_verifier, "v");
    assert_eq!(read.link, None);
    assert_eq!(
        read.created_at,
        start().checked_sub(Duration::from_hours(2)).unwrap()
    );
}

#[tokio::test]
async fn a_document_that_breaks_a_rule_of_the_state_is_invalid() {
    let f = fixture();
    let base = |provider: &str, created: &str, links: &str| {
        format!(
            r#"{{"provider":"{provider}","codeVerifier":"v","flowBindingHash":"h","redirectUri":"u","createdAt":"{created}"{links}}}"#
        )
    };
    let broken = [
        "not json".to_owned(),
        "{}".to_owned(),
        base("linkedin", "2026-12-17T10:00:00+00:00", ""),
        base("github", "yesterday", ""),
        base(
            "github",
            "2026-12-17T10:00:00+00:00",
            r#","linkUserId":"u""#,
        ),
        base(
            "github",
            "2026-12-17T10:00:00+00:00",
            r#","linkSessionId":"s""#,
        ),
    ];
    for (number, raw) in broken.iter().enumerate() {
        let state = format!("broken-{number}");
        f.kv.set(&key(&state), raw, STATE_TTL).await.unwrap();
        assert_eq!(
            f.store.consume(&state).await,
            Err(SocialFlowError::InvalidState),
            "{raw}"
        );
        assert_eq!(
            f.kv.get(&key(&state)).await,
            Ok(None),
            "the state is consumed anyway"
        );
    }
}

#[tokio::test]
async fn a_store_that_is_down_fails_the_flow_closed() {
    let clock = Arc::new(FakeClock::at(start()));
    let kv = Arc::new(FakeKeyValueStore::failing(clock));
    let store = KeyValueFlowStateStore::new(kv);
    let unavailable = |error: SocialFlowError| {
        matches!(
            error,
            SocialFlowError::StateStoreUnavailable { retry_after } if retry_after == test_support::kv::RETRY_AFTER
        )
    };

    assert!(unavailable(
        store.save("s", &flow(None), STATE_TTL).await.unwrap_err()
    ));
    assert!(unavailable(store.consume("s").await.unwrap_err()));
}

#[tokio::test]
async fn a_creation_time_before_the_epoch_cannot_be_written() {
    let f = fixture();
    let mut early = flow(None);
    early.created_at = SystemTime::UNIX_EPOCH - Duration::from_secs(1);

    assert_eq!(
        f.store.save("s5", &early, STATE_TTL).await,
        Err(SocialFlowError::InvalidState)
    );
}
