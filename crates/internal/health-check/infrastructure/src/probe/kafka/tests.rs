use std::sync::Arc;

use health_check_domain::{Dependency, HealthProbe as _};
use shared_domain::port::messaging::{BrokerHealth, MessagingError};

use super::KafkaProbe;

#[derive(Debug)]
struct State(Result<(), MessagingError>);

impl BrokerHealth for State {
    fn check(&self) -> Result<(), MessagingError> {
        self.0
    }
}

#[tokio::test]
async fn the_probe_answers_with_the_broker_state() {
    let up = KafkaProbe::new(Arc::new(State(Ok(()))));
    let down = KafkaProbe::new(Arc::new(State(Err(MessagingError::Unavailable))));

    assert_eq!(up.dependency(), Dependency::MessageBroker);
    assert!(up.check().await.is_ok());
    assert_eq!(
        down.check().await.unwrap_err().to_string(),
        "the message broker is unavailable"
    );
}
