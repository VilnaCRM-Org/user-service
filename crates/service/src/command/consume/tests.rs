use some_module_domain::ExampleApiResourceCreated;

use super::*;

#[test]
fn the_events_of_the_example_context_have_a_handler() {
    let handlers = handlers().unwrap();

    assert!(handlers.get(ExampleApiResourceCreated::NAME).is_some());
}

#[test]
fn the_consumer_reads_the_events_topic_and_its_retry_topic() {
    let mut args = ServeArgs::default();
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    args.app_env = Some("test".to_owned());
    args.kafka.bootstrap_servers = Some("k:9092".to_owned());
    let (config, _kafka) = worker::settings(args).unwrap();

    assert_eq!(
        consumed_topics(&config.messaging),
        ["service.events.v1", "service.events.v1.retry"]
    );
}
