//! The `Debug` output of the types that carry a secret: the type name is there, the secret is not.

use shared_application::graphql::Iterable;
use test_support::users::record;
use user_domain::session::ClientContext;

use crate::command::complete_two_factor::CompleteTwoFactorRequest;
use crate::command::confirm_password_reset::ConfirmPasswordReset;
use crate::command::confirm_user::{ConfirmUser, ConfirmationFound, ConfirmationTarget};
use crate::command::refresh_token::RefreshTokenRequest;
use crate::command::sign_in::SignInRequest;
use crate::command::sign_in::session::IssuedTokens;
use crate::command::social_link::{CompleteSocialLink, StartSocialLink};
use crate::command::social_sign_in::{SocialCallback, SocialDenial};
use crate::command::two_factor::issuer::IssuedCodes;
use crate::graphql::complete_two_factor::input::CompleteTwoFactorUserInput;
use crate::graphql::passkey_registration::PasskeyRegistrationCompleteUserInput;
use crate::graphql::passkey_sign_in::PasskeySignInCompleteUserInput;
use crate::graphql::passkey_sign_up::PasskeySignUpCompleteUserInput;
use crate::graphql::refresh_token::input::RefreshTokenUserInput;
use crate::graphql::sign_in::input::SignInUserInput;
use crate::graphql::two_factor::payload::AuthFields;
use crate::http::complete_two_factor::body::CompleteTwoFactorBody;
use crate::http::confirm_two_factor::RecoveryCodesOutput;
use crate::http::confirm_two_factor::body::ConfirmTwoFactorBody;
use crate::http::disable_two_factor::body::DisableTwoFactorBody;
use crate::http::refresh_token::body::RefreshTokenBody;
use crate::http::setup_two_factor::SetupTwoFactorOutput;
use crate::http::sign_in::body::SignInBody;
use crate::http::update_user::input::{Resolved, Sent};
use crate::query::get_user::UserView;

const SECRET: &str = "s3cr3t-value";

fn client() -> ClientContext {
    ClientContext {
        ip_address: "203.0.113.7".to_owned(),
        user_agent: "agent".to_owned(),
    }
}

const CLIENT: &str = r#"ClientContext { ip_address: "203.0.113.7", user_agent: "agent" }"#;

fn credential() -> Iterable {
    Iterable(async_graphql::Value::String(SECRET.to_owned()))
}

#[test]
fn a_confirm_password_reset_hides_the_token_and_the_password() {
    let command = ConfirmPasswordReset {
        token: SECRET.to_owned(),
        new_password: SECRET.to_owned(),
        client_address: String::new(),
    };

    assert_eq!(format!("{command:?}"), "ConfirmPasswordReset { .. }");
}

#[test]
fn a_confirm_user_hides_the_token() {
    let command = ConfirmUser {
        token_hash: SECRET.to_owned(),
        user: record("8be90127-9840-4235-a6da-39b8debfb223", "a@example.com"),
    };

    assert_eq!(format!("{command:?}"), "ConfirmUser { .. }");
}

#[test]
fn a_confirmation_target_hides_the_token() {
    let query = ConfirmationTarget {
        token: SECRET.to_owned(),
    };

    assert_eq!(format!("{query:?}"), "ConfirmationTarget { .. }");
}

#[test]
fn a_confirmation_found_hides_the_digest_and_the_address() {
    let user = record("8be90127-9840-4235-a6da-39b8debfb223", "ada@example.com");
    let found = ConfirmationFound {
        view: UserView {
            id: user.id.to_string(),
            email: user.email.clone(),
            initials: user.initials.clone(),
            confirmed: false,
            has_password: true,
            pending_email: None,
            two_factor_enabled: None,
            avatar_url: None,
        },
        token_hash: SECRET.to_owned(),
        user,
    };

    let shown = format!("{found:?}");

    assert!(shown.starts_with("ConfirmationFound {"), "{shown}");
    assert!(!shown.contains(SECRET), "{shown}");
    assert!(!shown.contains("ada@example.com"), "{shown}");
}

#[test]
fn a_refresh_token_request_hides_the_token() {
    let request = RefreshTokenRequest {
        refresh_token: SECRET.to_owned(),
        client_address: String::new(),
    };

    assert_eq!(format!("{request:?}"), "RefreshTokenRequest { .. }");
}

#[test]
fn a_sign_in_request_shows_the_client_and_hides_the_credentials() {
    let request = SignInRequest {
        email: "a@b.c".to_owned(),
        password: SECRET.to_owned(),
        remember_me: true,
        client: client(),
    };

    assert_eq!(
        format!("{request:?}"),
        format!("SignInRequest {{ remember_me: true, client: {CLIENT}, .. }}")
    );
}

#[test]
fn a_complete_two_factor_request_shows_the_client_and_hides_the_code() {
    let request = CompleteTwoFactorRequest {
        pending_session_id: SECRET.to_owned(),
        two_factor_code: SECRET.to_owned(),
        client: client(),
    };

    assert_eq!(
        format!("{request:?}"),
        format!("CompleteTwoFactorRequest {{ client: {CLIENT}, .. }}")
    );
}

#[test]
fn a_social_callback_shows_the_provider_and_hides_the_rest() {
    let callback = SocialCallback {
        provider: "github".to_owned(),
        code: SECRET.to_owned(),
        state: SECRET.to_owned(),
        flow_binding: SECRET.to_owned(),
        client: client(),
    };

    assert_eq!(
        format!("{callback:?}"),
        format!("SocialCallback {{ provider: \"github\", client: {CLIENT}, .. }}")
    );
}

#[test]
fn a_start_of_a_social_link_shows_the_provider_and_hides_the_rest() {
    let request = StartSocialLink {
        provider: "github".to_owned(),
        redirect_uri: SECRET.to_owned(),
        two_factor_code: Some(SECRET.to_owned()),
        client_address: String::new(),
    };

    assert_eq!(
        format!("{request:?}"),
        "StartSocialLink { provider: \"github\", .. }"
    );
}

#[test]
fn a_completed_social_link_shows_the_provider_and_hides_the_rest() {
    let request = CompleteSocialLink {
        provider: "github".to_owned(),
        code: SECRET.to_owned(),
        code_verifier: SECRET.to_owned(),
        client_address: String::new(),
    };

    assert_eq!(
        format!("{request:?}"),
        "CompleteSocialLink { provider: \"github\", .. }"
    );
}

#[test]
fn a_social_denial_shows_the_provider_and_hides_the_rest() {
    let denial = SocialDenial {
        provider: "github".to_owned(),
        state: SECRET.to_owned(),
        flow_binding: SECRET.to_owned(),
    };

    assert_eq!(
        format!("{denial:?}"),
        "SocialDenial { provider: \"github\", .. }"
    );
}

#[test]
fn the_passkey_inputs_show_the_mutation_id_and_hide_the_credential() {
    let registration = PasskeyRegistrationCompleteUserInput {
        client_mutation_id: Some("m1".to_owned()),
        challenge_id: SECRET.to_owned(),
        credential: credential(),
        label: Some(SECRET.to_owned()),
    };
    let sign_in = PasskeySignInCompleteUserInput {
        client_mutation_id: Some("m2".to_owned()),
        challenge_id: SECRET.to_owned(),
        credential: credential(),
    };
    let sign_up = PasskeySignUpCompleteUserInput {
        client_mutation_id: Some("m3".to_owned()),
        challenge_id: SECRET.to_owned(),
        credential: credential(),
        label: Some(SECRET.to_owned()),
        remember_me: Some(true),
    };

    assert_eq!(
        format!("{registration:?}"),
        "PasskeyRegistrationCompleteUserInput { client_mutation_id: Some(\"m1\"), .. }"
    );
    assert_eq!(
        format!("{sign_in:?}"),
        "PasskeySignInCompleteUserInput { client_mutation_id: Some(\"m2\"), .. }"
    );
    assert_eq!(
        format!("{sign_up:?}"),
        "PasskeySignUpCompleteUserInput { client_mutation_id: Some(\"m3\"), .. }"
    );
}

#[test]
fn the_two_factor_outputs_hide_the_secrets() {
    let codes = RecoveryCodesOutput {
        recovery_codes: vec![SECRET.to_owned()],
    };
    let setup = SetupTwoFactorOutput {
        otpauth_uri: SECRET.to_owned(),
        secret: SECRET.to_owned(),
    };

    assert_eq!(format!("{codes:?}"), "RecoveryCodesOutput { .. }");
    assert_eq!(format!("{setup:?}"), "SetupTwoFactorOutput { .. }");
}

#[test]
fn the_issued_secrets_hide_their_values() {
    let tokens = IssuedTokens {
        access_token: SECRET.to_owned(),
        refresh_token: SECRET.to_owned(),
    };
    let codes = IssuedCodes {
        plain: vec![SECRET.to_owned()],
        hashed: Vec::new(),
    };

    assert_eq!(format!("{tokens:?}"), "IssuedTokens { .. }");
    assert_eq!(format!("{codes:?}"), "IssuedCodes { .. }");
}

#[test]
fn the_graphql_inputs_show_the_mutation_id_and_hide_the_secrets() {
    let complete = CompleteTwoFactorUserInput {
        client_mutation_id: Some("m1".to_owned()),
        pending_session_id: SECRET.to_owned(),
        two_factor_code: SECRET.to_owned(),
    };
    let refresh = RefreshTokenUserInput {
        client_mutation_id: Some("m2".to_owned()),
        refresh_token: SECRET.to_owned(),
    };
    let sign_in = SignInUserInput {
        client_mutation_id: Some("m3".to_owned()),
        email: "a@b.c".to_owned(),
        password: SECRET.to_owned(),
        remember_me: Some(true),
    };

    assert_eq!(
        format!("{complete:?}"),
        "CompleteTwoFactorUserInput { client_mutation_id: Some(\"m1\"), .. }"
    );
    assert_eq!(
        format!("{refresh:?}"),
        "RefreshTokenUserInput { client_mutation_id: Some(\"m2\"), .. }"
    );
    assert_eq!(
        format!("{sign_in:?}"),
        "SignInUserInput { client_mutation_id: Some(\"m3\"), .. }"
    );
}

#[test]
fn the_two_factor_fields_show_their_id_and_hide_the_secrets() {
    let fields = AuthFields {
        raw_id: "auth-setup-two-factor",
        otpauth_uri: Some(SECRET.to_owned()),
        secret: Some(SECRET.to_owned()),
        recovery_codes: vec![SECRET.to_owned()],
    };

    assert_eq!(
        format!("{fields:?}"),
        "AuthFields { raw_id: \"auth-setup-two-factor\", .. }"
    );
}

#[test]
fn the_http_bodies_hide_their_secrets() {
    let complete = CompleteTwoFactorBody {
        pending_session_id: SECRET.to_owned(),
        two_factor_code: SECRET.to_owned(),
    };
    let confirm = ConfirmTwoFactorBody {
        two_factor_code: SECRET.to_owned(),
    };
    let disable = DisableTwoFactorBody {
        two_factor_code: SECRET.to_owned(),
    };
    let refresh = RefreshTokenBody {
        refresh_token: SECRET.to_owned(),
    };
    let sign_in = SignInBody {
        email: "a@b.c".to_owned(),
        password: SECRET.to_owned(),
        remember_me: true,
    };

    assert_eq!(format!("{complete:?}"), "CompleteTwoFactorBody { .. }");
    assert_eq!(format!("{confirm:?}"), "ConfirmTwoFactorBody { .. }");
    assert_eq!(format!("{disable:?}"), "DisableTwoFactorBody { .. }");
    assert_eq!(format!("{refresh:?}"), "RefreshTokenBody { .. }");
    assert_eq!(
        format!("{sign_in:?}"),
        "SignInBody { remember_me: true, .. }"
    );
}

#[test]
fn the_update_inputs_print_nothing_of_their_values() {
    let sent = Sent {
        email: Some(SECRET.to_owned()),
        initials: Some(SECRET.to_owned()),
        old_password: Some(SECRET.to_owned()),
        new_password: Some(SECRET.to_owned()),
        two_factor_code: Some(SECRET.to_owned()),
    };
    let resolved = Resolved {
        email: Some(SECRET.to_owned()),
        initials: None,
        new_password: Some(SECRET.to_owned()),
        old_password: Some(SECRET.to_owned()),
        two_factor_code: Some(SECRET.to_owned()),
    };

    assert_eq!(format!("{sent:?}"), "Sent { .. }");
    assert_eq!(format!("{resolved:?}"), "Resolved { .. }");
}
