use std::time::Duration;

use user_infrastructure::social::HttpBudget;

use super::settings;
use crate::bootstrap::tests::config;

#[test]
fn the_budget_of_the_provider_calls_is_the_configured_one() {
    let mut config = config("test");
    config.social.provider_connect_timeout = Duration::from_millis(321);
    config.social.provider_timeout = Duration::from_millis(4321);
    config.social.provider_max_retries = 4;

    let budget = settings(&config.social).budget;

    assert_eq!(
        budget,
        HttpBudget {
            connect_timeout: Duration::from_millis(321),
            timeout: Duration::from_millis(4321),
            max_retries: 4,
            retry_base_delay: HttpBudget::default().retry_base_delay,
        }
    );
}
