use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use async_trait::async_trait;
use serde_json::json;
use shared_application::http::ClientDetails;
use shared_domain::{CommandBus, ErasedBusError, ErasedMessage};
use user_domain::access_token::Principal;

use super::{SocialUnlinkMutation, UnlinkSocialIdentityUserInput};
use crate::command::social_unlink::{SocialUnlinkError, UnlinkSocialIdentity};
use crate::graphql::UsersQuery;
use crate::step_up::StepUpError;
use crate::testing::signed_in;

const SUCCESS: &str = "mutation($input: unlinkSocialIdentityUserInput!) { \
    unlinkSocialIdentityUser(input: $input) { clientMutationId } }";

/// Takes `UnlinkSocialIdentity`.
#[derive(Debug, Default)]
struct Commands {
    refusal: Option<fn() -> SocialUnlinkError>,
    dispatched: Mutex<Vec<UnlinkSocialIdentity>>,
}

#[async_trait]
impl CommandBus for Commands {
    async fn dispatch_erased(
        &self,
        _command_type: TypeId,
        name: &'static str,
        command: ErasedMessage,
    ) -> Result<(), ErasedBusError> {
        let Ok(command) = command.downcast::<UnlinkSocialIdentity>() else {
            return Err(ErasedBusError::NotRegistered { message: name });
        };
        self.dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(*command);
        self.refusal.map_or(Ok(()), |error| {
            Err(ErasedBusError::Handler(Box::new(error())))
        })
    }
}

async fn run(
    commands: &Arc<Commands>,
    query: &str,
    input: serde_json::Value,
    caller: Option<Principal>,
) -> async_graphql::Response {
    let bus: Arc<dyn CommandBus> = Arc::<Commands>::clone(commands);
    let schema = Schema::build(
        UsersQuery::default(),
        SocialUnlinkMutation,
        EmptySubscription,
    )
    .data(bus)
    .finish();
    let mut request =
        Request::new(query).variables(Variables::from_json(json!({ "input": input })));
    if let Some(principal) = caller {
        request = request.data(principal);
    }
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema.execute(request.data(client)).await
}

#[tokio::test]
async fn the_caller_unlinks_a_provider_and_gets_the_success_payload() {
    let commands = Arc::new(Commands::default());

    let response = run(
        &commands,
        SUCCESS,
        json!({"clientMutationId": "m1", "provider": "github", "twoFactorCode": "123456"}),
        Some(signed_in("8be90127-9840-4235-a6da-39b8debfb220")),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["unlinkSocialIdentityUser"]["clientMutationId"], "m1");
    let sent = commands.dispatched.lock().unwrap().clone();
    let [command] = sent.as_slice() else {
        panic!("expected one command");
    };
    assert_eq!(command.provider, "github");
    assert_eq!(command.two_factor_code.as_deref(), Some("123456"));
    assert_eq!(command.client_address, "203.0.113.9");
}

#[tokio::test]
async fn an_anonymous_caller_is_refused() {
    let commands = Arc::new(Commands::default());

    let response = run(&commands, SUCCESS, json!({"provider": "github"}), None).await;

    assert_eq!(response.errors[0].message, "Access Denied.");
    assert!(commands.dispatched.lock().unwrap().is_empty());
}

fn refused(error: fn() -> SocialUnlinkError) -> Arc<Commands> {
    Arc::new(Commands {
        refusal: Some(error),
        ..Commands::default()
    })
}

#[tokio::test]
async fn the_last_sign_in_method_is_a_409_with_its_code() {
    let commands = refused(|| SocialUnlinkError::LastSignInMethod);

    let response = run(
        &commands,
        SUCCESS,
        json!({"provider": "github"}),
        Some(signed_in("8be90127-9840-4235-a6da-39b8debfb220")),
    )
    .await;

    let error = &response.errors[0];
    assert_eq!(error.message, "error.last-sign-in-method");
    let extensions = serde_json::to_value(&error.extensions).unwrap();
    assert_eq!(extensions["code"], "LAST_SIGN_IN_METHOD");
    assert_eq!(extensions["status"], 409);
}

#[tokio::test]
async fn a_provider_that_is_not_linked_is_a_404_with_its_code() {
    let commands = refused(|| SocialUnlinkError::NotLinked);

    let response = run(
        &commands,
        SUCCESS,
        json!({"provider": "github"}),
        Some(signed_in("8be90127-9840-4235-a6da-39b8debfb220")),
    )
    .await;

    assert_eq!(
        response.errors[0].message,
        "error.social-identity-not-found"
    );
    let extensions = serde_json::to_value(&response.errors[0].extensions).unwrap();
    assert_eq!(extensions["code"], "SOCIAL_IDENTITY_NOT_FOUND");
    assert_eq!(extensions["status"], 404);
}

#[tokio::test]
async fn a_refused_step_up_is_reported() {
    let commands = refused(|| SocialUnlinkError::StepUp(StepUpError::ReauthenticationRequired));

    let response = run(
        &commands,
        SUCCESS,
        json!({"provider": "github"}),
        Some(signed_in("8be90127-9840-4235-a6da-39b8debfb220")),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
}

#[tokio::test]
async fn a_schema_without_the_command_bus_reports_it() {
    let schema = Schema::build(
        UsersQuery::default(),
        SocialUnlinkMutation,
        EmptySubscription,
    )
    .finish();
    let request = Request::new(SUCCESS).variables(Variables::from_json(
        json!({"input": {"provider": "github"}}),
    ));

    let response = schema.execute(request).await;

    assert_eq!(response.errors.len(), 1);
}

#[test]
fn the_debug_form_of_the_input_hides_the_code() {
    let input = UnlinkSocialIdentityUserInput {
        client_mutation_id: None,
        provider: "github".to_owned(),
        two_factor_code: Some("123456".to_owned()),
    };

    let printed = format!("{input:?}");

    assert!(printed.contains("github"));
    assert!(!printed.contains("123456"));
}
