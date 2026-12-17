use std::time::Duration;

use shared_domain::port::flags::FlagEvaluator as _;

use super::{FlagsSettings, OfrepFlags};

fn settings(url: Option<&str>) -> FlagsSettings {
    FlagsSettings {
        ofrep_url: url.map(str::to_owned),
        timeout: Duration::from_millis(200),
    }
}

#[tokio::test]
async fn without_a_relay_every_flag_takes_its_default() {
    let flags = OfrepFlags::new(&settings(None)).await;

    assert!(flags.evaluate("any", true).await);
    assert!(!flags.evaluate("any", false).await);
}

#[tokio::test]
async fn a_relay_that_is_down_gives_the_default_without_an_error() {
    let flags = OfrepFlags::new(&settings(Some("http://127.0.0.1:1/"))).await;

    assert!(flags.evaluate("any", true).await);
    assert!(!flags.evaluate("any", false).await);
}

#[tokio::test]
async fn a_relay_url_the_provider_rejects_is_treated_as_no_relay() {
    let flags = OfrepFlags::new(&settings(Some("ftp://flags"))).await;

    assert!(flags.evaluate("any", true).await);
}
