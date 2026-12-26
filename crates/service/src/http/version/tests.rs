use rstest::rstest;

use super::*;

#[rstest]
#[case("0123456789abcdef0123456789abcdef01234567", json!("0123456789abcdef0123456789abcdef01234567"))]
#[case("", Value::Null)]
#[tokio::test]
async fn it_names_the_commit_or_nothing(#[case] commit: &str, #[case] expected: Value) {
    let Json(body) = version(State(Arc::from(commit))).await;

    assert_eq!(body, json!({ "commit": expected }));
}
