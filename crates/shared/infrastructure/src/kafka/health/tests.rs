//! The broker state and its monitor against the in-memory broker of the client.

use std::sync::Arc;

use krafka::testing::{ApiKey, Control};

use super::*;
use crate::kafka::KafkaSecurity;
use crate::kafka::tests::{Broker, TOPIC, settings};

const WINDOW: Duration = Duration::from_secs(30);

fn monitor(broker: &Broker, state: &Arc<BrokerState>) -> BrokerMonitor {
    let fake = Arc::clone(&broker.fake);
    let metadata =
        KrafkaMetadata::with_builder(settings(KafkaSecurity::Plaintext), move || fake.kafka());
    BrokerMonitor::over(metadata, Arc::clone(state))
}

#[tokio::test(start_paused = true)]
async fn a_service_that_heard_nothing_is_unhealthy_until_an_answer_and_after_the_window() {
    let state = BrokerState::new(WINDOW);
    assert_eq!(state.check(), Err(MessagingError::Unavailable));

    state.succeeded();
    assert_eq!(state.check(), Ok(()));
    tokio::time::advance(WINDOW).await;

    assert_eq!(state.check(), Err(MessagingError::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn a_hundred_checks_send_the_brokers_nothing() {
    let broker = Broker::start(&[TOPIC]);
    let state = Arc::new(BrokerState::new(WINDOW));
    monitor(&broker, &state).refresh().await;
    broker.fake.clear_requests();

    for _ in 0..100 {
        assert_eq!(state.check(), Ok(()));
    }

    assert_eq!(broker.fake.requests().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_refresh_that_fails_notes_nothing() {
    let broker = Broker::start(&[TOPIC]);
    broker
        .fake
        .on(ApiKey::Metadata, |_request| Control::Silence);
    let state = Arc::new(BrokerState::new(WINDOW));

    monitor(&broker, &state).refresh().await;

    assert_eq!(state.check(), Err(MessagingError::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn the_monitor_keeps_the_state_fresh_until_it_is_stopped() {
    let broker = Broker::start(&[TOPIC]);
    let state = Arc::new(BrokerState::new(WINDOW));

    monitor(&broker, &state)
        .run(async {
            tokio::time::sleep(WINDOW * 4).await;
        })
        .await;

    assert_eq!(state.check(), Ok(()));
}

#[tokio::test]
async fn a_monitor_of_the_settings_is_built_without_a_connection() {
    let state = Arc::new(BrokerState::new(WINDOW));

    let shown = format!(
        "{:?}",
        BrokerMonitor::new(settings(KafkaSecurity::Plaintext), state)
    );

    assert!(shown.starts_with("BrokerMonitor"));
}
