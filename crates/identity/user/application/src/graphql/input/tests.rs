use async_graphql::registry::Registry;
use async_graphql::{ID, InputType, Value};
use shared_application::graphql::Iterable;

use crate::graphql::cancel_email_change::CancelEmailChangeUserInput;
use crate::graphql::confirm_email_change::ConfirmEmailChangeUserInput;
use crate::graphql::confirm_password_reset::ConfirmPasswordResetUserInput;
use crate::graphql::confirm_user::ConfirmUserInput;
use crate::graphql::passkey_registration::{
    PasskeyRegistrationCompleteUserInput, PasskeyRegistrationOptionsUserInput,
};
use crate::graphql::passkey_sign_in::{
    PasskeySignInCompleteUserInput, PasskeySignInOptionsUserInput,
};
use crate::graphql::passkey_sign_up::{
    PasskeySignUpCompleteUserInput, PasskeySignUpOptionsUserInput,
};
use crate::graphql::request_password_reset::RequestPasswordResetUserInput;
use crate::graphql::resend_confirmation::ResendEmailToUserInput;
use crate::graphql::set_password::SetPasswordUserInput;
use crate::graphql::social_unlink::UnlinkSocialIdentityUserInput;
use crate::graphql::update_user::UpdateUserInput;

/// Writes `sample` out, reads it back and reads what is no object, and registers its type.
fn check<T: InputType + std::fmt::Debug>(sample: &T, name: &str) {
    assert_eq!(T::type_name(), name);
    let mut registry = Registry::default();
    assert_eq!(T::create_type_info(&mut registry), format!("{name}!"));
    assert!(registry.types.contains_key(name));
    let written = sample.to_value();
    assert!(matches!(written, Value::Object(_)));
    let read = T::parse(Some(written.clone())).expect("the written input is read back");
    assert_eq!(read.to_value(), written);
    assert!(sample.as_raw_value().is_some());
    assert!(T::parse(None).is_err());
    assert!(T::parse(Some(Value::Null)).is_err());
}

fn text(value: &str) -> String {
    value.to_owned()
}

fn credential() -> Iterable {
    Iterable(Value::Object(async_graphql::indexmap::IndexMap::default()))
}

#[test]
fn every_input_object_writes_reads_and_registers_itself() {
    check(
        &ConfirmPasswordResetUserInput {
            client_mutation_id: Some(text("m")),
            token: text("t"),
            new_password: text("p"),
        },
        "confirmPasswordResetUserInput",
    );
    check(
        &UnlinkSocialIdentityUserInput {
            client_mutation_id: None,
            provider: text("github"),
            two_factor_code: Some(text("123456")),
        },
        "unlinkSocialIdentityUserInput",
    );
    check(
        &ConfirmUserInput {
            client_mutation_id: None,
            token: text("t"),
        },
        "confirmUserInput",
    );
    check(
        &ConfirmEmailChangeUserInput {
            client_mutation_id: None,
            token: text("t"),
        },
        "confirmEmailChangeUserInput",
    );
    check(
        &CancelEmailChangeUserInput {
            client_mutation_id: None,
            token: text("t"),
        },
        "cancelEmailChangeUserInput",
    );
    check(
        &PasskeyRegistrationOptionsUserInput {
            client_mutation_id: None,
        },
        "passkeyRegistrationOptionsUserInput",
    );
    check(
        &PasskeyRegistrationCompleteUserInput {
            client_mutation_id: None,
            challenge_id: text("c"),
            credential: credential(),
            label: Some(text("l")),
        },
        "passkeyRegistrationCompleteUserInput",
    );
    check(
        &PasskeySignInOptionsUserInput {
            client_mutation_id: None,
            email: text("a@b.c"),
            remember_me: Some(true),
        },
        "passkeySignInOptionsUserInput",
    );
    check(
        &PasskeySignInCompleteUserInput {
            client_mutation_id: None,
            challenge_id: text("c"),
            credential: credential(),
        },
        "passkeySignInCompleteUserInput",
    );
    check(
        &PasskeySignUpOptionsUserInput {
            client_mutation_id: None,
            email: text("a@b.c"),
            initials: text("AB"),
            display_name: None,
        },
        "passkeySignUpOptionsUserInput",
    );
    check(
        &PasskeySignUpCompleteUserInput {
            client_mutation_id: None,
            challenge_id: text("c"),
            credential: credential(),
            label: None,
            remember_me: None,
        },
        "passkeySignUpCompleteUserInput",
    );
    check(
        &RequestPasswordResetUserInput {
            client_mutation_id: None,
            email: text("a@b.c"),
        },
        "requestPasswordResetUserInput",
    );
    check(
        &ResendEmailToUserInput {
            client_mutation_id: None,
            id: ID::from("/api/users/1"),
        },
        "resendEmailToUserInput",
    );
    check(
        &SetPasswordUserInput {
            client_mutation_id: None,
            id: ID::from("/api/users/1"),
            new_password: text("p"),
            two_factor_code: None,
        },
        "setPasswordUserInput",
    );
    check(
        &UpdateUserInput {
            client_mutation_id: None,
            id: ID::from("/api/users/1"),
            new_password: None,
            password: None,
            email: None,
            initials: None,
            two_factor_code: None,
        },
        "updateUserInput",
    );
}
