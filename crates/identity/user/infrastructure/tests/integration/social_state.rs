use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::valkey::ValkeyStore;
use user_domain::social::{
    FlowState, FlowStateStore as _, LinkContext, STATE_TTL, SocialFlowError, SocialProvider,
};
use user_infrastructure::social::KeyValueFlowStateStore;
use user_infrastructure::social::state::key;

use crate::support::{WRITERS, at, dead_valkey_settings, valkey_settings};

fn flow() -> FlowState {
    FlowState {
        provider: SocialProvider::Google,
        code_verifier: "v".repeat(64),
        flow_binding_hash: "h".repeat(64),
        redirect_uri: "https://api.example.com/api/auth/social/google/callback".to_owned(),
        created_at: at(10),
        link: Some(LinkContext {
            user_id: "user-1".to_owned(),
            session_id: "session-1".to_owned(),
        }),
    }
}

fn store(settings_ok: bool) -> (KeyValueFlowStateStore, Arc<ValkeyStore>) {
    let valkey = Arc::new(
        ValkeyStore::new(if settings_ok {
            valkey_settings()
        } else {
            dead_valkey_settings()
        })
        .unwrap(),
    );
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&valkey);
    (KeyValueFlowStateStore::new(port), valkey)
}

#[tokio::test]
async fn a_state_round_trips_through_valkey_with_its_ttl() {
    let (store, valkey) = store(true);
    let state = "social-state-roundtrip";
    store.save(state, &flow(), STATE_TTL).await.unwrap();

    assert!(valkey.get(&key(state)).await.unwrap().is_some());
    assert_eq!(store.consume(state).await, Ok(Some(flow())));
    assert_eq!(store.consume(state).await, Ok(None));
}

#[tokio::test]
async fn a_state_expires_with_its_ttl() {
    let (store, _valkey) = store(true);
    let state = "social-state-expiry";
    store
        .save(state, &flow(), Duration::from_secs(1))
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(1500)).await;

    assert_eq!(store.consume(state).await, Ok(None));
}

#[tokio::test]
async fn of_eight_parallel_callbacks_with_one_state_exactly_one_gets_it() {
    let (store, _valkey) = store(true);
    let state = "social-state-race";
    store.save(state, &flow(), STATE_TTL).await.unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move { store.consume(state).await });
    }
    let results = tasks.join_all().await;

    let winners = results
        .into_iter()
        .filter(|result| matches!(result, Ok(Some(_))))
        .count();
    assert_eq!(winners, 1);
}

#[tokio::test]
async fn a_dead_valkey_fails_the_flow_closed_with_the_wait_of_the_store() {
    let (store, _valkey) = store(false);

    for error in [
        store.save("s", &flow(), STATE_TTL).await.unwrap_err(),
        store.consume("s").await.unwrap_err(),
    ] {
        assert_eq!(
            error,
            SocialFlowError::StateStoreUnavailable {
                retry_after: Duration::from_secs(1)
            }
        );
    }
}
