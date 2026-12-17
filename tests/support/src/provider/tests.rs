use std::sync::Arc;

use super::{FakeProvider, ProviderError, ProviderProfile};

fn profile() -> ProviderProfile {
    ProviderProfile {
        subject: "1234".to_owned(),
        email: Some("a@example.com".to_owned()),
        name: "Ada".to_owned(),
    }
}

#[test]
fn a_taught_code_is_exchanged_once() {
    let provider = FakeProvider::new();
    provider.accept("code", profile());

    assert_eq!(provider.exchange("code"), Ok(profile()));
    assert_eq!(provider.exchange("code"), Err(ProviderError::UnknownCode));
}

#[test]
fn an_unknown_code_is_rejected() {
    let provider = FakeProvider::default();

    assert_eq!(provider.exchange("nope"), Err(ProviderError::UnknownCode));
    assert_eq!(
        ProviderError::UnknownCode.to_string(),
        "the provider rejected the code"
    );
}

#[test]
fn a_failing_provider_is_unavailable_even_for_a_taught_code() {
    let provider = FakeProvider::failing();
    provider.accept("code", profile());

    assert_eq!(provider.exchange("code"), Err(ProviderError::Unavailable));
    assert_eq!(
        ProviderError::Unavailable.to_string(),
        "the provider is unavailable"
    );
}

#[test]
fn a_poisoned_provider_still_works() {
    let provider = Arc::new(FakeProvider::new());
    let poisoner = Arc::clone(&provider);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.profiles.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());
    provider.accept("code", profile());

    assert_eq!(provider.exchange("code"), Ok(profile()));
}
