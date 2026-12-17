use std::time::{Duration, SystemTime};

use super::{
    FLOW_BINDING_COOKIE, FLOW_COOKIE_PATH, FlowState, LinkContext, STATE_TTL, StartedFlow,
};
use crate::social::SocialProvider;

#[test]
fn the_constants_are_the_php_ones() {
    assert_eq!(FLOW_BINDING_COOKIE, "oauth_flow_binding");
    assert_eq!(FLOW_COOKIE_PATH, "/api/auth/social");
    assert_eq!(STATE_TTL, Duration::from_secs(600));
}

#[test]
fn debug_output_hides_the_secrets_of_a_flow() {
    let flow = FlowState {
        provider: SocialProvider::Github,
        code_verifier: "verifier-secret".to_owned(),
        flow_binding_hash: "hash-secret".to_owned(),
        redirect_uri: "https://api.example/callback".to_owned(),
        created_at: SystemTime::UNIX_EPOCH,
        link: Some(LinkContext {
            user_id: "u".to_owned(),
            session_id: "s".to_owned(),
        }),
    };
    let started = StartedFlow {
        authorization_url: "https://provider.example/auth".to_owned(),
        state: "state-secret".to_owned(),
        flow_binding_token: "binding-secret".to_owned(),
    };
    let text = format!("{flow:?} {started:?}");
    for secret in [
        "verifier-secret",
        "hash-secret",
        "state-secret",
        "binding-secret",
    ] {
        assert!(!text.contains(secret), "{secret} leaked");
    }
    assert!(text.contains("https://provider.example/auth"));
    assert!(text.contains("Github"));
}
