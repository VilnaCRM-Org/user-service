use async_graphql::{EmptyMutation, EmptySubscription, Schema};

use super::UsersQuery;

fn sdl() -> String {
    Schema::build(UsersQuery::default(), EmptyMutation, EmptySubscription)
        .finish()
        .sdl()
}

#[test]
fn the_area_adds_the_three_query_fields_and_the_user_type() {
    let sdl = sdl();

    assert!(sdl.contains("user(id: ID!): User"), "{sdl}");
    assert!(sdl.contains("users("), "{sdl}");
    assert!(sdl.contains("): UserCursorConnection"), "{sdl}");
    assert!(sdl.contains("meUser: User"), "{sdl}");
    for field in [
        "id: ID!",
        "confirmed: Boolean!",
        "twoFactorEnabled: Boolean",
        "hasPassword: Boolean",
        "pendingEmail: String",
        "avatarUrl: String",
        "email: String!",
        "initials: String!",
    ] {
        assert!(sdl.contains(field), "{field}\n{sdl}");
    }
    assert!(sdl.contains("type UserEdge"), "{sdl}");
    assert!(sdl.contains("type UserPageInfo"), "{sdl}");
}

#[test]
fn the_query_object_has_a_debug_form_without_its_fields() {
    assert_eq!(format!("{:?}", UsersQuery::default()), "UsersQuery { .. }");
}

#[test]
fn the_mutation_object_has_a_debug_form_without_its_fields() {
    assert_eq!(
        format!("{:?}", super::UsersMutation::default()),
        "UsersMutation { .. }"
    );
}

#[test]
fn the_auth_mutation_holds_its_four_fields_and_has_a_debug_form() {
    let sdl = Schema::build(
        UsersQuery::default(),
        super::AuthMutation::default(),
        EmptySubscription,
    )
    .finish()
    .sdl();

    assert!(sdl.contains("signInUser(input: signInUserInput!)"), "{sdl}");
    assert!(
        sdl.contains("refreshTokenUser(input: refreshTokenUserInput!)"),
        "{sdl}"
    );
    assert!(
        sdl.contains("signOutUser(input: signOutUserInput!)"),
        "{sdl}"
    );
    assert!(
        sdl.contains("signOutAllUser(input: signOutAllUserInput!)"),
        "{sdl}"
    );
    assert_eq!(
        format!("{:?}", super::AuthMutation::default()),
        "AuthMutation { .. }"
    );
}

#[test]
fn the_reset_mutation_object_has_a_debug_form_without_its_fields() {
    assert_eq!(
        format!("{:?}", super::ResetMutation::default()),
        "ResetMutation { .. }"
    );
}

#[test]
fn the_reset_area_adds_the_request_field_with_its_input_and_payload() {
    let sdl = Schema::build(
        UsersQuery::default(),
        super::ResetMutation::default(),
        EmptySubscription,
    )
    .finish()
    .sdl();

    assert!(
        sdl.contains(
            "requestPasswordResetUser(input: requestPasswordResetUserInput!): requestPasswordResetUserPayload"
        ),
        "{sdl}"
    );
    assert!(sdl.contains("input requestPasswordResetUserInput"), "{sdl}");
    assert!(
        sdl.contains("type requestPasswordResetUserPayload"),
        "{sdl}"
    );
}

#[test]
fn the_auth_mutation_holds_both_fields_and_has_a_debug_form() {
    let sdl = Schema::build(
        UsersQuery::default(),
        super::AuthMutation::default(),
        EmptySubscription,
    )
    .finish()
    .sdl();

    assert!(sdl.contains("signInUser(input: signInUserInput!)"), "{sdl}");
    assert!(
        sdl.contains("refreshTokenUser(input: refreshTokenUserInput!)"),
        "{sdl}"
    );
    assert_eq!(
        format!("{:?}", super::AuthMutation::default()),
        "AuthMutation { .. }"
    );
}

#[test]
fn the_passkeys_object_has_a_debug_form_without_its_fields_and_both_sign_in_steps() {
    assert_eq!(
        format!("{:?}", super::PasskeysMutation::default()),
        "PasskeysMutation { .. }"
    );
    let sdl = Schema::build(
        UsersQuery::default(),
        super::PasskeysMutation::default(),
        EmptySubscription,
    )
    .finish()
    .sdl();
    for field in [
        "passkeySignUpOptionsUser(input: passkeySignUpOptionsUserInput!)",
        "passkeySignInOptionsUser(input: passkeySignInOptionsUserInput!)",
        "passkeySignInCompleteUser(input: passkeySignInCompleteUserInput!)",
    ] {
        assert!(sdl.contains(field), "{sdl}");
    }
}

#[test]
fn the_profile_mutation_has_a_debug_form() {
    assert_eq!(
        format!("{:?}", super::ProfileMutation::default()),
        "ProfileMutation { .. }"
    );
}
