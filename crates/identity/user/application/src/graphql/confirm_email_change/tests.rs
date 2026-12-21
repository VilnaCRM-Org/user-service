use async_graphql::{EmptySubscription, Request, Schema};

use crate::graphql::{ProfileMutation, UsersQuery};

#[tokio::test]
async fn the_contract_names_the_input_the_payload_and_its_data() {
    let schema = Schema::build(
        UsersQuery::default(),
        ProfileMutation::default(),
        EmptySubscription,
    )
    .finish();
    let sdl = schema.sdl();

    assert!(sdl.contains(
        "confirmEmailChangeUser(input: confirmEmailChangeUserInput!): confirmEmailChangeUserPayload"
    ));
    assert!(sdl.contains(
        "input confirmEmailChangeUserInput {\n\tclientMutationId: String\n\ttoken: String!\n}"
    ));
    assert!(sdl.contains("type confirmEmailChangeUserPayloadData {\n\tid: ID!\n}"));
    assert!(sdl.contains("type confirmEmailChangeUserPayload {"));
}

#[tokio::test]
async fn the_input_does_not_print_the_token() {
    let query =
        r#"mutation { confirmEmailChangeUser(input: { token: "t" }) { clientMutationId } }"#;
    let schema = Schema::build(
        UsersQuery::default(),
        ProfileMutation::default(),
        EmptySubscription,
    )
    .finish();

    // Without the buses in the context the resolver answers an error, never the token.
    let response = schema.execute(Request::new(query)).await;

    assert!(!format!("{:?}", response.errors).contains("\"t\""));
}

#[test]
fn the_debug_form_of_the_input_leaves_the_token_out() {
    let input = super::ConfirmEmailChangeUserInput {
        client_mutation_id: None,
        token: "secret".to_owned(),
    };

    assert_eq!(format!("{input:?}"), "ConfirmEmailChangeUserInput { .. }");
}
