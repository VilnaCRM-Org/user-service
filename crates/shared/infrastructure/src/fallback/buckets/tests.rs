use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use shared_domain::breaker::OPEN_DURATION;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, Rejection, TokenBucketStore as _};

use super::super::doubles::{Mode, Pair, Switch};
use super::FallbackBuckets;

const SPEC: BucketSpec = BucketSpec {
    max_requests: 2,
    interval: Duration::from_secs(60),
};
const REJECTED: Consumption = Consumption::Rejected {
    retry_after: Duration::from_secs(60),
};

fn buckets(pair: &Pair) -> FallbackBuckets {
    FallbackBuckets::new(
        Arc::<Switch>::clone(&pair.valkey),
        Arc::<Switch>::clone(&pair.database),
        Arc::clone(&pair.guard),
        pair.metrics(),
    )
}

async fn take(buckets: &FallbackBuckets, times: usize) -> Vec<Consumption> {
    let mut answers = Vec::new();
    for _ in 0..times {
        answers.push(buckets.consume("signin:1", SPEC, UNIX_EPOCH).await.unwrap());
    }
    answers
}

#[tokio::test(start_paused = true)]
async fn a_valkey_that_answers_leaves_the_database_alone() {
    let pair = Pair::new();

    let answers = take(&buckets(&pair), 3).await;

    assert_eq!(
        answers,
        [Consumption::Accepted, Consumption::Accepted, REJECTED]
    );
    assert_eq!(pair.database.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn every_request_is_counted_in_the_database_from_the_first_failure_on() {
    let pair = Pair::new();
    pair.valkey.turn(Mode::Down);

    let answers = take(&buckets(&pair), 8).await;

    assert_eq!(answers[..2], [Consumption::Accepted, Consumption::Accepted]);
    assert!(answers[2..].iter().all(|answer| *answer == REJECTED));
    assert_eq!(pair.valkey.calls(), 5, "the breaker is open after five");
    assert_eq!(
        pair.sample(r#"user_service_store_fallback_total{use="rate_limit",outcome="served"}"#),
        "8"
    );
    assert_eq!(
        pair.sample("user_service_store_fallback_duration_seconds_count"),
        "8"
    );
}

#[tokio::test(start_paused = true)]
async fn switching_again_and_again_gives_one_more_budget_and_no_third() {
    let pair = Pair::new();
    let buckets = buckets(&pair);
    let mut accepted = 0;
    for round in 0..6 {
        let mode = if round % 2 == 0 { Mode::Up } else { Mode::Down };
        pair.valkey.turn(mode);
        tokio::time::advance(OPEN_DURATION).await;
        let answers = take(&buckets, 6).await;
        accepted += answers
            .iter()
            .filter(|answer| **answer == Consumption::Accepted)
            .count();
    }

    assert_eq!(accepted, 4);
}

#[tokio::test(start_paused = true)]
async fn a_token_whose_answer_was_lost_is_counted_again_and_never_not_at_all() {
    let pair = Pair::new();
    pair.valkey.turn(Mode::Mute);

    take(&buckets(&pair), 1).await;

    for store in [&pair.valkey, &pair.database] {
        assert_eq!(
            store.held.get_now("signin:1").unwrap().as_deref(),
            Some("1")
        );
    }
}

#[tokio::test(start_paused = true)]
async fn without_the_database_the_use_fails_and_is_counted_as_failed() {
    let pair = Pair::new();
    pair.valkey.turn(Mode::Down);
    pair.database.turn(Mode::Down);

    let answer = buckets(&pair).consume("signin:1", SPEC, UNIX_EPOCH).await;

    assert!(matches!(answer, Err(KeyValueError::Unavailable { .. })));
    assert_eq!(
        pair.sample(r#"user_service_store_fallback_total{use="rate_limit",outcome="failed"}"#),
        "1"
    );
}

#[tokio::test(start_paused = true)]
async fn a_sequence_with_a_resend_bucket_is_a_resend_and_names_the_bucket_that_refused() {
    let pair = Pair::new();
    pair.valkey.turn(Mode::Down);
    let empty = BucketSpec {
        max_requests: 0,
        ..SPEC
    };
    let sequence = [
        ("resend_confirmation:1".to_owned(), SPEC),
        ("global_api_anonymous:1".to_owned(), empty),
    ];

    let answer = buckets(&pair).consume_in_order(&sequence, UNIX_EPOCH).await;

    assert_eq!(
        answer,
        Ok(Some(Rejection {
            index: 1,
            retry_after: SPEC.interval
        }))
    );
    assert_eq!(
        pair.sample(r#"user_service_store_fallback_total{use="resend",outcome="served"}"#),
        "1"
    );
}
