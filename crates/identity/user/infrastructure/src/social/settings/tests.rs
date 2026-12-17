use user_domain::social::SocialProvider;

use super::{SocialSettings, is_graph_version};
use crate::social::client::{InvalidProviderSettings, ProviderCredentials};
use crate::social::http::HttpBudget;

fn credentials(provider: &str, on: bool) -> ProviderCredentials {
    ProviderCredentials {
        client_id: if on {
            format!("{provider}-id")
        } else {
            String::new()
        },
        client_secret: format!("{provider}-secret"),
        redirect_uri: format!("https://api.example.com/api/auth/social/{provider}/callback"),
    }
}

fn settings(on: [bool; 4]) -> SocialSettings {
    SocialSettings {
        github: credentials("github", on[0]),
        google: credentials("google", on[1]),
        facebook: credentials("facebook", on[2]),
        twitter: credentials("twitter", on[3]),
        facebook_graph_api_version: "v19.0".to_owned(),
        budget: HttpBudget::default(),
    }
}

#[test]
fn every_provider_with_a_client_id_is_switched_on_in_php_order() {
    let providers = settings([true; 4]).providers().unwrap();
    assert_eq!(providers.supported(), SocialProvider::ALL);
}

#[test]
fn a_provider_without_a_client_id_is_registered_all_the_same_as_in_php() {
    let providers = settings([false; 4]).providers().unwrap();
    assert_eq!(providers.supported(), SocialProvider::ALL);
}

#[test]
fn a_provider_without_an_application_starts_a_flow_with_empty_parameters() {
    let mut empty = settings([false; 4]);
    empty.github.redirect_uri = String::new();
    let providers = empty.providers().unwrap();

    let url = providers
        .get("github")
        .unwrap()
        .authorization_url("state", "challenge");

    assert!(url.ends_with("&client_id="), "{url}");
    assert!(url.contains("&redirect_uri=&"), "{url}");
}

#[test]
fn the_facebook_version_is_checked_for_every_registered_facebook() {
    let mut bad = settings([true; 4]);
    bad.facebook_graph_api_version = "19".to_owned();
    assert_eq!(
        bad.providers().unwrap_err(),
        InvalidProviderSettings::GraphVersion
    );

    let mut off = settings([true, true, false, true]);
    off.facebook_graph_api_version = "19".to_owned();
    assert_eq!(
        off.providers().unwrap_err(),
        InvalidProviderSettings::GraphVersion
    );
}

#[test]
fn a_redirect_uri_that_is_no_url_is_refused() {
    let mut bad = settings([true, false, false, false]);
    bad.github.redirect_uri = "not a url".to_owned();
    assert_eq!(
        bad.providers().unwrap_err(),
        InvalidProviderSettings::Url(SocialProvider::Github)
    );
}

#[test]
fn graph_versions_are_v_number_dot_number() {
    for good in ["v19.0", "v2.4", "v100.12"] {
        assert!(is_graph_version(good), "{good}");
    }
    for bad in [
        "", "v", "19.0", "v19", "v19.", "v.0", "v19.0.1", "V19.0", "v1a.0", "v19.x",
    ] {
        assert!(!is_graph_version(bad), "{bad}");
    }
}
