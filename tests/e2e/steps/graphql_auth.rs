//! Steps of `graphql_authentication.feature`, in the wording of the PHP `UserGraphQLAuthenticationContext`,
//! `UserGraphQLSecurityContext`, `UserGraphQLResponseContext` and `SecurityHardeningContext`: the
//! authentication mutations, the query limits, the batch defence, the introspection switch and the
//! shape of the payloads and of the errors.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::fmt::Write as _;

use cucumber::{given, then, when};
use serde_json::{Value, json};
use service::config::AppEnv;

use crate::steps::avatar::{current_user_id, user_id};
use crate::steps::profile::insert_user;
use crate::steps::sign_in::{DEFAULT_TOTP_SECRET, store_two_factor_secret};
use crate::world::AppWorld;

/// The endpoint of GraphQL.
const ENDPOINT: &str = "/api/graphql";
/// The password of an account that a step creates.
const PASSWORD: &str = "passWORD1";
/// The deepest query accepted, and the most complex one.
const DEPTH_LIMIT: usize = 20;
const COMPLEXITY_LIMIT: usize = 500;

/// What the GraphQL steps remember between the steps of a scenario.
#[derive(Debug, Default)]
pub(crate) struct GraphqlScenario {
    /// The mutation or query field whose answer the `Then` steps read.
    query_name: String,
    /// The environment the application runs in, when the scenario names one.
    pub(crate) app_env: Option<AppEnv>,
}

/// The string literal of GraphQL for `text`.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// Sends the GraphQL document `query` as a JSON request.
async fn send_query(world: &mut AppWorld, query: &str) {
    let body = json!({ "query": query }).to_string();
    world
        .send("POST", ENDPOINT, Some("application/json"), &body)
        .await;
}

/// Sends `payload` as the JSON body of a GraphQL request, as it is.
async fn send_raw(world: &mut AppWorld, payload: &str) {
    world
        .send("POST", ENDPOINT, Some("application/json"), payload)
        .await;
}

/// The mutation field of the PHP name of an authentication mutation.
fn mutation_field(name: &str) -> String {
    match name {
        "resetPassword" => "requestPasswordResetUser".to_owned(),
        other => format!("{other}User"),
    }
}

/// The selection of an authentication mutation, as the PHP context asks for it.
fn selection(name: &str) -> &'static str {
    match name {
        "signIn" => "success twoFactorEnabled accessToken refreshToken pendingSessionId",
        "setupTwoFactor" => "success otpauthUri secret",
        "confirmTwoFactor" | "regenerateRecoveryCodes" => "success recoveryCodes",
        _ => "success",
    }
}

/// Sends the authentication mutation `name` with the input fields `args`; a signed-in scenario
/// user has an account first.
async fn send_auth_mutation(world: &mut AppWorld, name: &str, args: &str) {
    if world.principal().is_some() {
        current_user_id(world).await;
    }
    let field = mutation_field(name);
    let query = format!(
        "mutation {{ {field}(input: {{ {args} }}) {{ user {{ {} }} }} }}",
        selection(name)
    );
    world.graphql.query_name = field;
    send_query(world, &query).await;
}

#[when(expr = "I send a GraphQL mutation {string} with email {string} and password {string}")]
async fn sign_in_mutation(world: &mut AppWorld, name: String, email: String, password: String) {
    let args = format!(
        "email: {}, password: {}",
        literal(&email),
        literal(&password)
    );
    send_auth_mutation(world, &name, &args).await;
}

#[when(expr = "I send a GraphQL mutation {string} with code {string}")]
async fn code_mutation(world: &mut AppWorld, name: String, code: String) {
    let args = format!("twoFactorCode: {}", literal(&code));
    send_auth_mutation(world, &name, &args).await;
}

#[when(expr = "I send a GraphQL mutation {string}")]
async fn no_argument_mutation(world: &mut AppWorld, name: String) {
    send_auth_mutation(world, &name, "").await;
}

/// The mutation `field` of the user CRUD, with `input` and the `selection` of the `user`.
pub(super) async fn send_user_mutation(
    world: &mut AppWorld,
    field: &str,
    input: &str,
    selection: &str,
) {
    world.graphql.query_name = field.to_owned();
    send_query(
        world,
        &format!("mutation {{ {field}(input: {{ {input} }}) {{ user {{ {selection} }} }} }}"),
    )
    .await;
}

#[when(
    regex = r#"^I execute GraphQL mutation createUser with email "([^"]*)", initials "([^"]*)", password "([^"]*)"$"#
)]
async fn create_user_mutation(
    world: &mut AppWorld,
    email: String,
    initials: String,
    password: String,
) {
    let input = format!(
        "email: {}, initials: {}, password: {}",
        literal(&email),
        literal(&initials),
        literal(&password)
    );
    send_user_mutation(world, "createUser", &input, "id email initials").await;
}

#[when(expr = "I execute GraphQL mutation updateUser for user {string}")]
async fn update_user_mutation(world: &mut AppWorld, id: String) {
    let input = format!(
        "id: {}, email: \"attacker-update@test.com\", password: {}",
        literal(&format!("/api/users/{id}")),
        literal(PASSWORD)
    );
    send_user_mutation(world, "updateUser", &input, "id email").await;
}

#[when(expr = "I execute GraphQL mutation deleteUser for user {string}")]
async fn delete_user_mutation(world: &mut AppWorld, id: String) {
    let input = format!("id: {}", literal(&format!("/api/users/{id}")));
    send_user_mutation(world, "deleteUser", &input, "id").await;
}

#[when(
    expr = "I execute GraphQL mutation deleteUser for user {string} with the two-factor code {string}"
)]
async fn delete_user_mutation_with_code(world: &mut AppWorld, id: String, code: String) {
    let input = format!(
        "id: {}, twoFactorCode: {}",
        literal(&format!("/api/users/{id}")),
        literal(&code)
    );
    send_user_mutation(world, "deleteUser", &input, "id").await;
}

#[when("I send a GraphQL query for user collection")]
async fn user_collection_query(world: &mut AppWorld) {
    world.graphql.query_name = "users".to_owned();
    send_query(world, "{ users(first: 1) { edges { node { id email } } } }").await;
}

#[when("I send a GraphQL query for the current user")]
async fn current_user_query(world: &mut AppWorld) {
    world.graphql.query_name = "meUser".to_owned();
    send_query(world, "{ meUser { id email initials confirmed } }").await;
}

/// The introspection query for the fields of the mutation root.
const MUTATION_TYPES: &str = "{ __schema { mutationType { fields { name } } } }";

#[when("I send a GraphQL introspection query for mutation types")]
async fn introspect_mutation_types(world: &mut AppWorld) {
    send_query(world, MUTATION_TYPES).await;
}

#[when("I send a GraphQL introspection query")]
async fn introspect(world: &mut AppWorld) {
    send_query(world, "query { __schema { queryType { name } } }").await;
}

/// A query nested `depth` levels deep, as the PHP suite builds it.
fn depth_query_body(depth: usize) -> String {
    let mut selection = "name kind".to_owned();
    for _ in 0..depth {
        selection = format!("name kind ofType {{ {selection} }}");
    }
    format!("__type(name: \"User\") {{ fields {{ type {{ {selection} }} }} }}")
}

/// A query of `count` aliased user collections.
fn complexity_query_body(count: usize) -> String {
    let mut body = String::new();
    for index in 1..=count {
        write!(
            body,
            "userQuery{index}: users(first: 1) {{ edges {{ node {{ id }} }} }} "
        )
        .expect("a string takes the text");
    }
    body
}

#[when("I send a GraphQL query with depth exactly 20")]
async fn depth_exactly(world: &mut AppWorld) {
    send_query(
        world,
        &format!("query {{ {} }}", depth_query_body(DEPTH_LIMIT)),
    )
    .await;
}

#[when("I send a GraphQL query with depth greater than 20")]
async fn depth_over(world: &mut AppWorld) {
    let body = depth_query_body(DEPTH_LIMIT + 5);
    send_query(world, &format!("query {{ {body} }}")).await;
}

#[when("I send a GraphQL query with complexity exactly 500")]
async fn complexity_exactly(world: &mut AppWorld) {
    let body = complexity_query_body(COMPLEXITY_LIMIT);
    send_query(world, &format!("query {{ {body} }}")).await;
}

#[when("I send a GraphQL query with complexity greater than 500")]
async fn complexity_over(world: &mut AppWorld) {
    let body = complexity_query_body(COMPLEXITY_LIMIT + 20);
    send_query(world, &format!("query {{ {body} }}")).await;
}

#[when(expr = "I send a GraphQL query with depth {int} and complexity {int}")]
async fn depth_and_complexity(world: &mut AppWorld, depth: usize, complexity: usize) {
    let query = format!(
        "query {{ {} {} }}",
        depth_query_body(depth),
        complexity_query_body(complexity)
    );
    send_query(world, &query).await;
}

#[when(expr = "I send a GraphQL batch request with {int} queries as JSON array")]
async fn batch_of(world: &mut AppWorld, count: usize) {
    let queries: Vec<Value> = (0..count)
        .map(|_| json!({"query": "{ users { edges { node { id } } } }"}))
        .collect();
    send_raw(world, &Value::Array(queries).to_string()).await;
}

#[when("I send a GraphQL batch request as empty JSON array")]
async fn empty_batch(world: &mut AppWorld) {
    send_raw(world, "[]").await;
}

#[when("I send a single GraphQL query as JSON object")]
async fn single_query(world: &mut AppWorld) {
    send_raw(
        world,
        &json!({"query": "{ users(first: 1) { edges { node { id } } } }"}).to_string(),
    )
    .await;
}

#[given(expr = "the application environment is {string}")]
fn application_environment(world: &mut AppWorld, environment: String) {
    world.graphql.app_env = Some(match environment.trim_matches(['"', '\'']) {
        "test" => AppEnv::Test,
        "dev" => AppEnv::Dev,
        "prod" => AppEnv::Prod,
        other => panic!("unsupported application environment \"{other}\""),
    });
}

#[given(expr = "user {string} has 2FA enabled")]
async fn user_has_two_factor(world: &mut AppWorld, email: String) {
    user_id(world, &email).await;
    store_two_factor_secret(world, &email, DEFAULT_TOTP_SECRET).await;
}

#[given(expr = "user with id {string} exists")]
async fn user_with_id_exists(world: &mut AppWorld, id: String) {
    insert_user(world, &id, PASSWORD, true).await;
}

/// The answer of the field the scenario asked for: `data.<field>`.
fn answer(world: &AppWorld) -> Value {
    let json = world.reply().json();
    json.pointer(&format!("/data/{}", world.graphql.query_name))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no `{}` in {}",
                world.graphql.query_name,
                world.reply().body
            )
        })
}

/// The `user` object of the answer of the mutation the scenario asked for.
fn payload(world: &AppWorld) -> Value {
    let user = answer(world).get("user").cloned();
    match user {
        Some(user) if user.is_object() => user,
        other => panic!("no user object ({other:?}) in {}", world.reply().body),
    }
}

/// The text of a member of the payload, `None` when it is missing, null or not text.
fn text_of(payload: &Value, name: &str) -> Option<String> {
    payload.get(name).and_then(Value::as_str).map(str::to_owned)
}

fn non_empty(payload: &Value, name: &str) -> bool {
    text_of(payload, name).is_some_and(|text| !text.is_empty())
}

#[then("the GraphQL auth response should contain issued tokens")]
fn issued_tokens(world: &mut AppWorld) {
    let payload = payload(world);
    assert_eq!(payload["success"], json!(true));
    assert!(non_empty(&payload, "accessToken"), "no access token");
    assert!(non_empty(&payload, "refreshToken"), "no refresh token");
    assert!(
        world.reply().header_values("set-cookie").is_empty(),
        "a GraphQL sign-in sets no cookie: {:?}",
        world.reply().header_values("set-cookie")
    );
}

#[then("the GraphQL auth response should contain a pending two-factor session")]
fn pending_session(world: &mut AppWorld) {
    let payload = payload(world);
    assert_eq!(payload["success"], json!(true));
    assert_eq!(payload["twoFactorEnabled"], json!(true));
    assert!(
        non_empty(&payload, "pendingSessionId"),
        "no pending session"
    );
    assert!(
        !non_empty(&payload, "accessToken"),
        "an access token was issued"
    );
}

#[then("the GraphQL auth response should contain setup details")]
fn setup_details(world: &mut AppWorld) {
    let payload = payload(world);
    assert_eq!(payload["success"], json!(true));
    assert!(non_empty(&payload, "otpauthUri"), "no otpauth URI");
    assert!(non_empty(&payload, "secret"), "no secret");
}

#[then("the GraphQL auth response should contain recovery codes")]
fn recovery_codes(world: &mut AppWorld) {
    let payload = payload(world);
    assert_eq!(payload["success"], json!(true));
    assert!(
        payload["recoveryCodes"]
            .as_array()
            .is_some_and(|codes| !codes.is_empty()),
        "no recovery codes"
    );
}

#[then("the GraphQL auth response should indicate success")]
fn auth_succeeds(world: &mut AppWorld) {
    let json = world.reply().json();
    assert!(json.get("errors").is_none(), "body: {}", world.reply().body);
    let data = json
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.values().next())
        .unwrap_or_else(|| panic!("no data in {}", world.reply().body));
    assert!(!data.is_null(), "body: {}", world.reply().body);
    if let Some(success) = data.pointer("/user/success") {
        assert_eq!(success, &json!(true), "body: {}", world.reply().body);
    }
}

#[then("the GraphQL response should contain a valid user")]
fn valid_user(world: &mut AppWorld) {
    let user = payload(world);
    assert!(user.get("id").is_some() && user.get("email").is_some());
}

#[then("the GraphQL response should contain the updated user")]
fn updated_user(world: &mut AppWorld) {
    valid_user(world);
}

#[then("the GraphQL response should confirm deletion")]
fn confirms_deletion(world: &mut AppWorld) {
    assert!(
        world
            .reply()
            .json()
            .pointer(&format!("/data/{}", world.graphql.query_name))
            .is_some(),
        "body: {}",
        world.reply().body
    );
}

#[then("the GraphQL response should contain user data")]
fn contains_user_data(world: &mut AppWorld) {
    assert!(
        world.reply().json().get("data").is_some(),
        "body: {}",
        world.reply().body
    );
}

#[then("the GraphQL response should not contain user data")]
fn no_user_data(world: &mut AppWorld) {
    let json = world.reply().json();
    let answered = json
        .pointer(&format!("/data/{}", world.graphql.query_name))
        .is_some_and(|answer| !answer.is_null());
    assert!(!answered, "body: {}", world.reply().body);
}

#[then(expr = "the GraphQL response should contain {string}")]
fn response_has_key(world: &mut AppWorld, key: String) {
    assert!(
        world.reply().json().get(&key).is_some(),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the GraphQL error should contain {string}")]
fn error_has_key(world: &mut AppWorld, key: String) {
    let json = world.reply().json();
    assert!(
        json.pointer("/errors/0")
            .is_some_and(|error| error.get(&key).is_some()),
        "body: {}",
        world.reply().body
    );
}

#[then("the response should contain a GraphQL error")]
fn contains_error(world: &mut AppWorld) {
    assert!(
        !error_messages(world).is_empty(),
        "body: {}",
        world.reply().body
    );
}

/// The messages of the errors of the response.
fn error_messages(world: &AppWorld) -> Vec<String> {
    world
        .reply()
        .json()
        .get("errors")
        .and_then(Value::as_array)
        .map_or_default(|errors| {
            errors
                .iter()
                .filter_map(|error| error.get("message").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
}

/// Asserts that an error message mentions `fragment`, in any case.
fn error_mentions(world: &AppWorld, fragment: &str) {
    let messages = error_messages(world);
    assert!(
        messages
            .iter()
            .any(|message| message.to_lowercase().contains(fragment)),
        "no error about {fragment}: {messages:?}"
    );
}

#[then("the response should contain a GraphQL error about depth")]
fn error_about_depth(world: &mut AppWorld) {
    error_mentions(world, "depth");
}

#[then("the response should contain a GraphQL error about complexity")]
fn error_about_complexity(world: &mut AppWorld) {
    error_mentions(world, "complexity");
}

#[then(expr = "the response should contain {string} mutation")]
fn contains_mutation(world: &mut AppWorld, name: String) {
    assert!(
        world.reply().body.contains(&name),
        "the schema has no {name} mutation"
    );
}

#[then(expr = "the response should not contain {string} mutation")]
fn lacks_mutation(world: &mut AppWorld, name: String) {
    assert!(
        !world.reply().body.contains(&name),
        "the schema has a {name} mutation"
    );
}
