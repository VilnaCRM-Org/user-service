//! Steps that fill the buckets of the in-app rate limiters before a request, in the PHP wording.

use std::time::SystemTime;

use cucumber::given;
use shared_application::rate_limit::Target;
use shared_domain::Clock as _;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore as _};

use crate::world::{AppWorld, base_config};

/// The address that every scenario request comes from.
const LOOPBACK: &str = "127.0.0.1";

/// Takes `count` tokens of the bucket of `target`, as `count` requests of that limiter would.
async fn consume(world: &mut AppWorld, target: &Target, count: u32) {
    let limit = base_config()
        .rate_limits
        .get(target.limiter)
        .expect("the limiter is configured");
    let spec = BucketSpec {
        max_requests: limit.max_requests,
        interval: limit.interval,
    };
    let key = format!("{}:{}", target.limiter, target.key);
    let buckets = world.rate_limit_buckets();
    let now: SystemTime = world.fakes().clock.now();
    for _ in 0..count {
        let answer = buckets.consume(&key, spec, now).await;
        assert!(
            matches!(
                answer,
                Ok(Consumption::Accepted | Consumption::Rejected { .. })
            ),
            "the buckets answer"
        );
    }
}

/// Takes `count` tokens of `limiter` for the address of every scenario request.
async fn consume_loopback(world: &mut AppWorld, limiter: &'static str, count: u32) {
    consume(world, &Target::ip(limiter, LOOPBACK), count).await;
}

#[given(expr = "{int} sign-in requests from the same IP have been sent within 1 minute")]
async fn sign_in_from_ip(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "signin_ip", count).await;
}

#[given("the sign-in rate limit for IP has been exceeded")]
async fn sign_in_limit_exceeded(world: &mut AppWorld) {
    consume_loopback(world, "signin_ip", 10).await;
}
