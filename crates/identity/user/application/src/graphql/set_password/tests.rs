use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use async_trait::async_trait;
use serde_json::json;
use shared_application::http::ClientDetails;
use shared_domain::{CommandBus, ErasedBusError, ErasedMessage, QueryBus};
use user_domain::access_token::Principal;
use user_domain::user::PasswordAlreadySet;

use crate::command::set_password::{SetPassword, SetPasswordError};
use crate::error::UserReadError;
use crate::graphql::{ProfileMutation, UsersQuery};
use crate::http::update_user::doubles::{OWNER, view};
use crate::query::get_user::{GetUser, UserView};
use crate::step_up::StepUpError;
use crate::testing::signed_in;

const MUTATION: &str = "mutation($input: setPasswordUserInput!) { \
    setPasswordUser(input: $input) { clientMutationId user { id hasPassword } } }";

/// Reads one account and takes `SetPassword`.
#[derive(Debug)]
struct Buses {
    read: Result<UserView, UserReadError>,
    refusal: fn() -> Option<SetPasswordError>,
    dispatched: Mutex<Vec<SetPassword>>,
}

impl Buses {
    fn new() -> Self {
        Self {
            read: Ok(UserView {
                has_password: false,
                ..view()
            }),
            refusal: || None,
            dispatched: Mutex::default(),
        }
    }

    fn dispatched(&self) -> Vec<SetPassword> {
        self.dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl QueryBus for Buses {
    async fn ask_erased(
        &self,
        _query_type: TypeId,
        name: &'static str,
        query: ErasedMessage,
    ) -> Result<ErasedMessage, ErasedBusError> {
        if query.downcast::<GetUser>().is_err() {
            return Err(ErasedBusError::NotRegistered { message: name });
        }
        match &self.read {
            Ok(view) => Ok(Box::new(view.clone())),
            Err(error) => Err(ErasedBusError::Handler(Box::new(error.clone()))),
        }
    }
}

#[async_trait]
impl CommandBus for Buses {
    async fn dispatch_erased(
        &self,
        _command_type: TypeId,
        name: &'static str,
        command: ErasedMessage,
    ) -> Result<(), ErasedBusError> {
        let Ok(command) = command.downcast::<SetPassword>() else {
            return Err(ErasedBusError::NotRegistered { message: name });
        };
        self.dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(*command);
        (self.refusal)().map_or(Ok(()), |error| {
            Err(ErasedBusError::Handler(Box::new(error)))
        })
    }
}

async fn run(
    buses: &Arc<Buses>,
    input: serde_json::Value,
    caller: Option<Principal>,
) -> async_graphql::Response {
    let queries: Arc<dyn QueryBus> = Arc::<Buses>::clone(buses);
    let commands: Arc<dyn CommandBus> = Arc::<Buses>::clone(buses);
    let schema = Schema::build(
        UsersQuery::default(),
        ProfileMutation::default(),
        EmptySubscription,
    )
    .data(queries)
    .data(commands)
    .finish();
    let mut request =
        Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })));
    if let Some(principal) = caller {
        request = request.data(principal);
    }
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema.execute(request.data(client)).await
}

fn iri() -> String {
    format!("/api/users/{OWNER}")
}

fn message(response: &async_graphql::Response) -> String {
    response.errors[0].message.clone()
}

#[tokio::test]
async fn the_owner_sets_the_first_password_and_gets_the_user_back() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"clientMutationId": "m1", "id": iri(), "newPassword": "Passw0rd1", "twoFactorCode": "123456"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["setPasswordUser"]["clientMutationId"], "m1");
    assert_eq!(data["setPasswordUser"]["user"]["id"], iri());
    let sent = buses.dispatched();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].id, OWNER);
    assert_eq!(sent[0].new_password, "Passw0rd1");
    assert_eq!(sent[0].two_factor_code.as_deref(), Some("123456"));
    assert_eq!(sent[0].client_address, "203.0.113.9");
}

#[tokio::test]
async fn an_anonymous_caller_is_refused() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"id": iri(), "newPassword": "Passw0rd1"}),
        None,
    )
    .await;

    assert_eq!(message(&response), "Access Denied.");
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn an_identifier_that_is_no_iri_is_not_found() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"id": "nope", "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(message(&response), "error.not.found.graphql");
}

#[tokio::test]
async fn a_missing_user_is_not_found() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::NotFound);

    let response = run(
        &Arc::new(buses),
        json!({"id": iri(), "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
}

#[tokio::test]
async fn a_broken_rule_is_reported_and_nothing_is_dispatched() {
    for password in ["", "short", "alllowercase1", "NoDigitsHere"] {
        let buses = Arc::new(Buses::new());

        let response = run(
            &buses,
            json!({"id": iri(), "newPassword": password}),
            Some(signed_in(OWNER)),
        )
        .await;

        assert_eq!(response.errors.len(), 1, "{password}");
        assert_eq!(buses.dispatched().len(), 0);
    }
}

#[tokio::test]
async fn a_code_that_is_too_long_is_reported() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"id": iri(), "newPassword": "Passw0rd1", "twoFactorCode": "1".repeat(33)}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn an_account_with_a_password_answers_conflict() {
    let mut buses = Buses::new();
    buses.refusal = || Some(SetPasswordError::AlreadySet(PasswordAlreadySet));

    let response = run(
        &Arc::new(buses),
        json!({"id": iri(), "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(message(&response), "error.password-already-set");
}

#[tokio::test]
async fn the_step_up_refusals_are_reported() {
    let mut buses = Buses::new();
    buses.refusal = || {
        Some(SetPasswordError::StepUp(
            StepUpError::ReauthenticationRequired,
        ))
    };

    let response = run(
        &Arc::new(buses),
        json!({"id": iri(), "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(message(&response), "Re-authentication required.");
}

#[tokio::test]
async fn the_remaining_failures_map_to_their_problems() {
    use axum::http::StatusCode;
    use shared_domain::BusError;
    use user_domain::user::UserRepositoryError;

    use super::of_set_password;

    let status = |error: BusError<SetPasswordError>| of_set_password(error).status;
    assert_eq!(
        status(BusError::Handler(SetPasswordError::NotFound)),
        StatusCode::NOT_FOUND.as_u16()
    );
    assert_eq!(
        status(BusError::Handler(SetPasswordError::Forbidden)),
        StatusCode::FORBIDDEN.as_u16()
    );
    assert_eq!(
        status(BusError::Handler(SetPasswordError::AlreadySet(
            PasswordAlreadySet
        ))),
        StatusCode::CONFLICT.as_u16()
    );
    assert_eq!(
        status(BusError::Handler(SetPasswordError::Users(
            UserRepositoryError::Unavailable
        ))),
        StatusCode::INTERNAL_SERVER_ERROR.as_u16()
    );
    assert_eq!(
        status(BusError::NotRegistered { message: "x" }),
        StatusCode::INTERNAL_SERVER_ERROR.as_u16()
    );
}

#[test]
fn the_debug_output_hides_the_password() {
    let input = super::SetPasswordUserInput {
        client_mutation_id: None,
        id: iri().into(),
        new_password: "Passw0rd1".to_owned(),
        two_factor_code: Some("123456".to_owned()),
    };

    let printed = format!("{input:?}");

    assert!(printed.contains(OWNER));
    assert!(!printed.contains("Passw0rd1"));
    assert!(!printed.contains("123456"));
}
