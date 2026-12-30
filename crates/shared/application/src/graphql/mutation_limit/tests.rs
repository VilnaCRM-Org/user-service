use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_graphql::{EmptySubscription, Name, Object, Request, Schema, Value};
use rstest::rstest;

use super::{DOCUMENT_TOO_LARGE, MutationLimit, REPEATED_MUTATION, TOO_MANY_MUTATIONS};

struct Query;

#[Object]
impl Query {
    async fn ping(&self) -> bool {
        true
    }
}

struct Mutation(Arc<AtomicUsize>);

#[Object]
impl Mutation {
    async fn change(&self) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst);
        true
    }
}

fn schema(runs: &Arc<AtomicUsize>) -> Schema<Query, Mutation, EmptySubscription> {
    Schema::build(Query, Mutation(Arc::clone(runs)), EmptySubscription)
        .extension(MutationLimit::new(3))
        .finish()
}

#[rstest]
#[case::aliases("mutation { a: change b: change c: change d: change }")]
#[case::repeated("mutation { change change change change }")]
#[case::inline("mutation { a: change ... on Mutation { b: change c: change d: change } }")]
#[case::fragment("mutation { a: change ...F ...F } fragment F on Mutation { b: change c: change }")]
#[case::other_operation("mutation A { a: change b: change } mutation B { c: change d: change }")]
#[case::fragments_that_double(
    "mutation { ...A } fragment A on Mutation { ...B ...B } \
     fragment B on Mutation { ...C ...C } fragment C on Mutation { change }"
)]
#[tokio::test]
async fn too_many_mutations_run_nothing(#[case] query: &str) {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs)
        .execute(Request::new(query).operation_name("A"))
        .await;

    assert_eq!(response.errors.len(), 1, "{query}");
    let error = response.errors.first().unwrap();
    assert_eq!(error.message, "A request may hold at most 3 mutations.");
    let extensions = error.extensions.as_ref().unwrap();
    assert_eq!(
        extensions.get("code"),
        Some(&Value::from(TOO_MANY_MUTATIONS))
    );
    assert_eq!(extensions.get("status"), Some(&Value::from(400)));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[rstest]
#[case::plain("mutation { change change }")]
#[case::alias("mutation { a: change a: change }")]
#[case::inline("mutation { change ... on Mutation { change } }")]
#[case::fragment("mutation { ...F ...F } fragment F on Mutation { change }")]
#[case::typename("mutation { change: __typename ... on Mutation { change } }")]
#[case::typename_after("mutation { ... on Mutation { a: change } a: __typename }")]
#[case::typename_fragment("mutation { a: __typename ...F } fragment F on Mutation { a: change }")]
#[tokio::test]
async fn two_mutations_of_one_response_name_run_nothing(#[case] query: &str) {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs).execute(Request::new(query)).await;

    assert_eq!(response.errors.len(), 1, "{query}");
    let extensions = response.errors.first().unwrap().extensions.as_ref();
    assert_eq!(
        extensions.unwrap().get("code"),
        Some(&Value::from(REPEATED_MUTATION))
    );
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn two_operations_may_use_the_same_response_name() {
    let runs = Arc::new(AtomicUsize::new(0));
    let query = "mutation A { change } mutation B { change }";

    let response = schema(&runs)
        .execute(Request::new(query).operation_name("A"))
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[rstest]
#[case::at_the_limit("mutation { a: change b: change c: change }", 3)]
#[case::typenames("mutation { __typename __typename a: change }", 1)]
#[case::typename("mutation { __typename a: change b: change c: change }", 3)]
#[case::through_a_fragment(
    "mutation { ...F a: change } fragment F on Mutation { b: change c: change }",
    3
)]
#[tokio::test]
async fn mutations_up_to_the_limit_run(#[case] query: &str, #[case] expected: usize) {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs).execute(Request::new(query)).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(runs.load(Ordering::SeqCst), expected);
}

#[tokio::test]
async fn a_fragment_that_spreads_itself_runs_nothing() {
    let runs = Arc::new(AtomicUsize::new(0));
    let query = "mutation { ...A } fragment A on Mutation { ...A ...A }";

    let response = schema(&runs).execute(Request::new(query)).await;

    assert_ne!(response.errors, Vec::new());
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_query_has_no_limit_of_this_kind() {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs)
        .execute(Request::new("{ a: ping b: ping c: ping d: ping }"))
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
}

#[tokio::test]
async fn a_mutation_with_too_many_selections_runs_nothing_and_says_so() {
    let runs = Arc::new(AtomicUsize::new(0));
    let fields = "__typename ".repeat(10_001);
    let query = format!("mutation {{ change {fields}}}");

    let response = schema(&runs).execute(Request::new(query)).await;

    let error = response.errors.first().unwrap();
    assert_eq!(
        error.message,
        "The request is too large, nested too deeply, or has a name that is too long or a block string that does not end."
    );
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

/// `levels` fragments on `root`, each of which spreads the next one twice.
fn doubling(operation: &str, root: &str, levels: usize) -> String {
    let fragments: Vec<String> = (0..levels)
        .map(|level| {
            let next = level.saturating_add(1);
            format!("fragment F{level} on {root} {{ ...F{next} ...F{next} }} ")
        })
        .collect();
    format!(
        "{operation} {{ ...F0 }} {} fragment F{levels} on {root} {{ __typename }}",
        fragments.concat()
    )
}

#[rstest]
#[case::query("query", "Query")]
#[case::mutation("mutation", "Mutation")]
#[tokio::test]
async fn fragments_that_multiply_are_refused_before_they_are_followed(
    #[case] operation: &str,
    #[case] root: &str,
) {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs)
        .execute(Request::new(doubling(operation, root, 30)))
        .await;

    let error = response.errors.first().unwrap();
    assert_eq!(
        error.extensions.as_ref().unwrap().get("code"),
        Some(&Value::from(DOCUMENT_TOO_LARGE))
    );
}

#[tokio::test]
async fn a_few_fragments_may_spread_each_other() {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs)
        .execute(Request::new(doubling("query", "Query", 4)))
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
}

#[tokio::test]
async fn a_spread_of_an_unknown_fragment_is_left_to_the_validation() {
    let runs = Arc::new(AtomicUsize::new(0));

    let response = schema(&runs)
        .execute(Request::new("mutation { ...Missing }"))
        .await;

    let error = response.errors.first().unwrap();
    assert!(error.message.contains("Missing"), "{}", error.message);
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[rstest]
#[case::braces(format!("{}1{}", "{a: ".repeat(65), "}".repeat(65)))]
#[case::brackets(format!("{}1{}", "[".repeat(65), "]".repeat(65)))]
#[case::name("a".repeat(129))]
#[case::open_block("\"\"\"b\"".to_owned())]
#[tokio::test]
async fn a_document_that_the_rate_limiters_cannot_read_runs_nothing(#[case] value: String) {
    let runs = Arc::new(AtomicUsize::new(0));
    let query =
        format!("mutation A {{ change }} mutation B($v: Int) {{ change(x: [$v, {value}]) }}");

    let response = schema(&runs)
        .execute(Request::new(query).operation_name("A"))
        .await;

    let error = response.errors.first().unwrap();
    assert_eq!(
        error.extensions.as_ref().unwrap().get("code"),
        Some(&Value::from(DOCUMENT_TOO_LARGE))
    );
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_large_variable_in_many_places_runs_nothing() {
    let runs = Arc::new(AtomicUsize::new(0));
    let list = Value::List(vec![Value::from(1); 1_000]);
    let query = format!(
        "query($v: Int) {{ __typename @skip(if: [{}]) }}",
        "$v ".repeat(200)
    );
    let mut request = Request::new(query);
    request.variables.insert(Name::new("v"), list);

    let response = schema(&runs).execute(request).await;

    let error = response.errors.first().unwrap();
    assert_eq!(
        error.extensions.as_ref().unwrap().get("code"),
        Some(&Value::from(DOCUMENT_TOO_LARGE))
    );
}
