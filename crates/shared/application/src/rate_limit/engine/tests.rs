use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_domain::Clock;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, Rejection, TokenBucketStore};
use test_support::clock::FakeClock;

use super::{MissingLimit, RateLimitGate, RateLimiter, Verdict, storage_key};
use crate::rate_limit::catalogue::LIMITERS;
use crate::rate_limit::memory::InMemoryBuckets;
use crate::rate_limit::request::{
    BearerIdentity, Callers, NoPendingSessions, PendingSessions, RequestFacts,
};
use crate::rate_limit::target::Target;

#[derive(Debug)]
struct Identity;

impl BearerIdentity for Identity {
    fn subject(&self, token: &str) -> Option<String> {
        (token == "good").then(|| "u-1".to_owned())
    }
}

#[derive(Debug)]
struct Sessions;

#[async_trait::async_trait]
impl PendingSessions for Sessions {
    async fn user_of(&self, session_id: &str) -> Option<String> {
        (session_id == "s1").then(|| "u-9".to_owned())
    }
}

#[derive(Debug, Default)]
struct Recorder {
    keys: Mutex<Vec<String>>,
    inner: InMemoryBuckets,
}

impl Recorder {
    fn keys(&self) -> Vec<String> {
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait::async_trait]
impl TokenBucketStore for Recorder {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(key.to_owned());
        self.inner.consume(key, spec, now).await
    }
}

/// Answers a whole sequence in one call, as the Valkey store does, and counts the calls.
#[derive(Debug, Default)]
struct OneCall {
    calls: Mutex<Vec<Vec<String>>>,
    inner: InMemoryBuckets,
}

impl OneCall {
    fn calls(&self) -> Vec<Vec<String>> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait::async_trait]
impl TokenBucketStore for OneCall {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        self.inner.consume(key, spec, now).await
    }

    async fn consume_in_order(
        &self,
        buckets: &[(String, BucketSpec)],
        now: SystemTime,
    ) -> Result<Option<Rejection>, KeyValueError> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(buckets.iter().map(|(key, _spec)| key.clone()).collect());
        for (index, (key, spec)) in buckets.iter().enumerate() {
            if let Consumption::Rejected { retry_after } =
                self.inner.consume(key, *spec, now).await?
            {
                return Ok(Some(Rejection { index, retry_after }));
            }
        }
        Ok(None)
    }
}

#[derive(Debug)]
struct Down;

#[async_trait::async_trait]
impl TokenBucketStore for Down {
    async fn consume(
        &self,
        _key: &str,
        _spec: BucketSpec,
        _now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_secs(7),
        })
    }
}

fn limits(max_requests: u32) -> HashMap<&'static str, BucketSpec> {
    LIMITERS
        .iter()
        .map(|limiter| {
            (
                limiter.name,
                BucketSpec {
                    max_requests,
                    interval: Duration::from_secs(60),
                },
            )
        })
        .collect()
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::at(
        UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000_000))
            .unwrap(),
    ))
}

fn gate(
    store: Arc<dyn TokenBucketStore>,
    clock: &Arc<FakeClock>,
    max_requests: u32,
) -> RateLimitGate {
    let clock: Arc<dyn Clock> = Arc::<FakeClock>::clone(clock);
    RateLimitGate::new(
        RateLimiter::new(store, clock, limits(max_requests)).unwrap(),
        Callers::new(Arc::new(Identity)),
        Arc::new(Sessions),
    )
}

fn facts<'a>(
    method: &'a str,
    path: &'a str,
    body: &'a str,
    authorization: &'a str,
) -> RequestFacts<'a> {
    RequestFacts {
        method,
        path,
        query: "",
        content_type: "application/json",
        authorization,
        auth_cookie: "",
        body,
        client_ip: "203.0.113.7",
    }
}

#[test]
fn a_limiter_without_a_limit_is_refused_at_construction() {
    let mut partial = limits(1);
    partial.remove("signin_ip");
    let clock: Arc<dyn Clock> = clock();

    let built = RateLimiter::new(Arc::new(InMemoryBuckets::new()), clock, partial);

    assert_eq!(built.unwrap_err(), MissingLimit("signin_ip"));
}

#[tokio::test]
async fn a_request_outside_the_api_takes_no_token() {
    let store = Arc::new(Recorder::default());
    let gate = gate(Arc::<Recorder>::clone(&store), &clock(), 1);

    let verdict = gate.check(&facts("GET", "/health", "", "")).await;

    assert_eq!(verdict, Verdict::Allowed);
    assert_eq!(store.keys(), Vec::<String>::new());
}

#[tokio::test]
async fn the_request_after_the_limit_is_refused_by_its_limiter_with_the_wait() {
    let gate = gate(Arc::new(InMemoryBuckets::new()), &clock(), 2);
    let request = facts("POST", "/api/reset-password", "", "");

    assert_eq!(gate.check(&request).await, Verdict::Allowed);
    assert_eq!(gate.check(&request).await, Verdict::Allowed);
    assert_eq!(
        gate.check(&request).await,
        Verdict::Limited {
            limiter: "password_reset_ip",
            retry_after: Duration::from_secs(30)
        }
    );
}

#[tokio::test]
async fn the_bucket_refills_with_the_clock() {
    let clock = clock();
    let gate = gate(Arc::new(InMemoryBuckets::new()), &clock, 1);
    let request = facts("POST", "/api/reset-password", "", "");

    assert_eq!(gate.check(&request).await, Verdict::Allowed);
    assert!(matches!(
        gate.check(&request).await,
        Verdict::Limited { .. }
    ));
    clock.advance(Duration::from_secs(61));
    assert_eq!(gate.check(&request).await, Verdict::Allowed);
}

#[tokio::test]
async fn an_endpoint_limiter_comes_before_the_global_one_and_a_refusal_spares_the_global_bucket() {
    let store = Arc::new(Recorder::default());
    let gate = gate(Arc::<Recorder>::clone(&store), &clock(), 1);
    let request = facts("POST", "/api/reset-password", "", "");

    let first = gate.check(&request).await;
    let second = gate.check(&request).await;

    assert_eq!(first, Verdict::Allowed);
    assert!(matches!(
        second,
        Verdict::Limited {
            limiter: "password_reset_ip",
            ..
        }
    ));
    assert_eq!(
        store.keys(),
        vec![
            "password_reset_ip:ip:203.0.113.7",
            "global_api_anonymous:ip:203.0.113.7",
            "password_reset_ip:ip:203.0.113.7",
        ]
    );
}

#[tokio::test]
async fn the_global_limiter_of_a_signed_in_caller_is_the_authenticated_one() {
    let store = Arc::new(Recorder::default());
    let gate = gate(Arc::<Recorder>::clone(&store), &clock(), 5);

    gate.check(&facts("GET", "/api/anything", "", "Bearer good"))
        .await;
    gate.check(&facts("GET", "/api/anything", "", "Bearer bad"))
        .await;

    assert_eq!(
        store.keys(),
        vec![
            "global_api_authenticated:ip:203.0.113.7",
            "global_api_anonymous:ip:203.0.113.7",
        ]
    );
}

#[tokio::test]
async fn the_global_limiter_refuses_the_request_after_its_limit() {
    let gate = gate(Arc::new(InMemoryBuckets::new()), &clock(), 1);
    let request = facts("GET", "/api/anything", "", "");

    assert_eq!(gate.check(&request).await, Verdict::Allowed);
    assert!(matches!(
        gate.check(&request).await,
        Verdict::Limited {
            limiter: "global_api_anonymous",
            ..
        }
    ));
}

#[tokio::test]
async fn a_graphql_request_takes_the_tokens_of_each_mutation_then_the_deferred_ones_then_the_global_one()
 {
    let store = Arc::new(Recorder::default());
    let gate = gate(Arc::<Recorder>::clone(&store), &clock(), 5);
    let body = serde_json::json!({ "query":
        "mutation { a: signInUser(input: {email: \"Ada@x.y\"}) { id } \
         b: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } }" })
    .to_string();

    let verdict = gate.check(&facts("POST", "/api/graphql", &body, "")).await;

    assert_eq!(verdict, Verdict::Allowed);
    let keys = store.keys();
    assert_eq!(keys.len(), 5);
    assert_eq!(keys[0], "signin_ip:ip:203.0.113.7");
    assert_eq!(keys[1], "signin_email:email:ada@x.y");
    assert_eq!(keys[2], "twofa_verification_ip:ip:203.0.113.7");
    assert_eq!(keys[3], "twofa_verification_user:user:u-9");
    assert_eq!(keys[4], "global_api_anonymous:ip:203.0.113.7");
}

#[tokio::test]
async fn an_avatar_upload_is_counted_after_the_other_endpoint_limiters() {
    let store = Arc::new(Recorder::default());
    let gate = gate(Arc::<Recorder>::clone(&store), &clock(), 5);

    gate.check(&facts("POST", "/api/users/u-1/avatar", "", "Bearer good"))
        .await;

    assert_eq!(
        store.keys(),
        vec![
            "user_avatar:user:u-1",
            "global_api_authenticated:ip:203.0.113.7",
        ]
    );
}

#[tokio::test]
async fn an_unreachable_store_is_a_verdict_with_the_wait_of_the_store() {
    let gate = gate(Arc::new(Down), &clock(), 5);

    assert_eq!(
        gate.check(&facts("GET", "/api/anything", "", "")).await,
        Verdict::Unavailable {
            retry_after: Duration::from_secs(7)
        }
    );
}

#[tokio::test]
async fn a_limiter_that_is_not_in_the_catalogue_is_unavailable() {
    let clock: Arc<dyn Clock> = clock();
    let limiter = RateLimiter::new(Arc::new(InMemoryBuckets::new()), clock, limits(1)).unwrap();

    let verdict = limiter.consume(&Target::ip("nope", "1.2.3.4")).await;

    assert_eq!(
        verdict,
        Verdict::Unavailable {
            retry_after: Duration::from_secs(1)
        }
    );
}

#[test]
fn the_key_of_a_bucket_is_the_limiter_and_what_it_counts() {
    assert_eq!(
        storage_key(&Target::email("signin_email", "ada@example.com")),
        "signin_email:email:ada@example.com"
    );
    assert_eq!(
        storage_key(&Target::user("signout", "u-1")),
        "signout:user:u-1"
    );
    assert_eq!(
        storage_key(&Target::client("oauth_token", "web")),
        "oauth_token:client:web"
    );
}

#[tokio::test]
async fn without_pending_sessions_the_two_factor_user_limiter_is_not_counted() {
    let store = Arc::new(Recorder::default());
    let clock: Arc<dyn Clock> = clock();
    let gate = RateLimitGate::new(
        RateLimiter::new(Arc::<Recorder>::clone(&store), clock, limits(5)).unwrap(),
        Callers::new(Arc::new(Identity)),
        Arc::new(NoPendingSessions),
    );

    gate.check(&facts(
        "POST",
        "/api/signin/2fa",
        r#"{"pendingSessionId":"s1"}"#,
        "",
    ))
    .await;

    assert_eq!(
        store.keys(),
        vec![
            "twofa_verification_ip:ip:203.0.113.7",
            "global_api_anonymous:ip:203.0.113.7",
        ]
    );
}

#[tokio::test]
async fn a_two_factor_user_whose_bucket_is_empty_is_limited_after_the_immediate_limiters() {
    let store = Arc::new(InMemoryBuckets::new());
    let clock = clock();
    let spec = BucketSpec {
        max_requests: 1,
        interval: Duration::from_secs(60),
    };
    store
        .consume("twofa_verification_user:user:u-9", spec, clock.now())
        .await
        .unwrap();
    let gate = gate(Arc::<InMemoryBuckets>::clone(&store), &clock, 1);
    let body = r#"{"query":"mutation { completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } }"}"#;

    let verdict = gate.check(&facts("POST", "/api/graphql", body, "")).await;

    assert!(matches!(
        verdict,
        Verdict::Limited {
            limiter: "twofa_verification_user",
            ..
        }
    ));
}

#[tokio::test]
async fn the_endpoint_and_the_global_buckets_are_taken_in_one_round_trip_in_that_order() {
    let store = Arc::new(OneCall::default());
    let gate = gate(Arc::<OneCall>::clone(&store), &clock(), 5);

    let verdict = gate
        .check(&facts("POST", "/api/reset-password", "", ""))
        .await;

    assert_eq!(verdict, Verdict::Allowed);
    assert_eq!(
        store.calls(),
        vec![vec![
            "password_reset_ip:ip:203.0.113.7".to_owned(),
            "global_api_anonymous:ip:203.0.113.7".to_owned(),
        ]]
    );
}

#[tokio::test]
async fn a_refusal_of_the_endpoint_bucket_leaves_the_global_bucket_untouched_in_the_batch() {
    let mut sized = limits(1);
    sized.insert(
        "global_api_anonymous",
        BucketSpec {
            max_requests: 2,
            interval: Duration::from_secs(60),
        },
    );
    let clock: Arc<dyn Clock> = clock();
    let gate = RateLimitGate::new(
        RateLimiter::new(Arc::new(OneCall::default()), clock, sized).unwrap(),
        Callers::new(Arc::new(Identity)),
        Arc::new(Sessions),
    );
    let reset = facts("POST", "/api/reset-password", "", "");
    let other = facts("GET", "/api/anything", "", "");

    assert_eq!(gate.check(&reset).await, Verdict::Allowed);
    assert!(matches!(
        gate.check(&reset).await,
        Verdict::Limited {
            limiter: "password_reset_ip",
            ..
        }
    ));
    // The global bucket held two tokens and the refused request must not have taken one.
    assert_eq!(gate.check(&other).await, Verdict::Allowed);
    assert!(matches!(
        gate.check(&other).await,
        Verdict::Limited {
            limiter: "global_api_anonymous",
            ..
        }
    ));
}

#[tokio::test]
async fn a_request_that_waits_for_a_lookup_takes_the_global_bucket_after_it_in_a_second_call() {
    let store = Arc::new(OneCall::default());
    let gate = gate(Arc::<OneCall>::clone(&store), &clock(), 5);
    let body = serde_json::json!({ "query":
        "mutation { b: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } }" })
    .to_string();

    let verdict = gate.check(&facts("POST", "/api/graphql", &body, "")).await;

    assert_eq!(verdict, Verdict::Allowed);
    let calls = store.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0], ["twofa_verification_ip:ip:203.0.113.7"]);
    assert_eq!(calls[1], ["twofa_verification_user:user:u-9"]);
    assert_eq!(calls[2], ["global_api_anonymous:ip:203.0.113.7"]);
}

#[tokio::test]
async fn a_deferred_refusal_spares_the_global_bucket() {
    let store = Arc::new(OneCall::default());
    let gate = gate(Arc::<OneCall>::clone(&store), &clock(), 1);
    let body = serde_json::json!({ "query":
        "mutation { b: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } }" })
    .to_string();
    let request = facts("POST", "/api/graphql", &body, "");
    // Another address, so that its immediate bucket is full and only the bucket of the user, which
    // the first request emptied, refuses.
    let elsewhere = RequestFacts {
        client_ip: "203.0.113.8",
        ..facts("POST", "/api/graphql", &body, "")
    };

    assert_eq!(gate.check(&request).await, Verdict::Allowed);
    let second = gate.check(&elsewhere).await;

    assert!(matches!(
        second,
        Verdict::Limited {
            limiter: "twofa_verification_user",
            ..
        }
    ));
    let calls = store.calls();
    assert_eq!(
        calls.len(),
        5,
        "no call for the global bucket of the second request"
    );
    assert_eq!(calls[3], ["twofa_verification_ip:ip:203.0.113.8"]);
    assert_eq!(calls[4], ["twofa_verification_user:user:u-9"]);
    assert_eq!(
        gate.check(&facts_from("GET", "/api/anything", "203.0.113.8"))
            .await,
        Verdict::Allowed,
        "the global bucket of the refused address still holds its token"
    );
}

#[tokio::test]
async fn a_refused_immediate_bucket_spares_the_deferred_and_global_buckets() {
    let store = Arc::new(OneCall::default());
    let gate = gate(Arc::<OneCall>::clone(&store), &clock(), 1);
    let body = serde_json::json!({ "query":
        "mutation { b: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } }" })
    .to_string();
    let request = facts("POST", "/api/graphql", &body, "");

    assert_eq!(gate.check(&request).await, Verdict::Allowed);
    let second = gate.check(&request).await;

    assert!(matches!(
        second,
        Verdict::Limited {
            limiter: "twofa_verification_ip",
            ..
        }
    ));
    assert_eq!(store.calls().len(), 4);
}

fn facts_from<'a>(method: &'a str, path: &'a str, client_ip: &'a str) -> RequestFacts<'a> {
    RequestFacts {
        client_ip,
        ..facts(method, path, "", "")
    }
}

#[tokio::test]
async fn buckets_before_a_limiter_without_a_limit_are_charged_and_a_refusal_comes_first() {
    let store = Arc::new(OneCall::default());
    let clock: Arc<dyn Clock> = clock();
    let limiter = RateLimiter::new(Arc::<OneCall>::clone(&store), clock, limits(1)).unwrap();
    let targets = [
        Target::ip("signin_ip", "1.2.3.4"),
        Target::ip("nope", "1.2.3.4"),
    ];

    let first = limiter.consume_all(&targets).await;
    let second = limiter.consume_all(&targets).await;

    assert_eq!(
        first,
        Verdict::Unavailable {
            retry_after: Duration::from_secs(1)
        }
    );
    assert!(matches!(
        second,
        Verdict::Limited {
            limiter: "signin_ip",
            ..
        }
    ));
    assert_eq!(store.calls().len(), 2);
}
