use async_graphql::Value;
use shared_application::graphql::Iterable;
use user_domain::two_factor::TotpSetup;

use super::{
    AuthFields, ConfirmTwoFactorUserPayload, DisableTwoFactorUserPayload,
    RegenerateRecoveryCodesUserPayload, SetupTwoFactorUserPayload,
};

fn codes() -> Vec<String> {
    vec!["AAAA-0000".to_owned(), "AAAA-0001".to_owned()]
}

#[test]
fn a_setup_carries_the_uri_and_the_secret() {
    let fields = AuthFields::of_setup(TotpSetup {
        secret: "S".to_owned(),
        otpauth_uri: "otpauth://x".to_owned(),
    });

    assert_eq!(fields.raw_id, "auth-setup-two-factor");
    assert_eq!(
        fields.iri().as_str(),
        "/api/auth_payloads/auth-setup-two-factor"
    );
    assert_eq!(fields.otpauth_uri.as_deref(), Some("otpauth://x"));
    assert_eq!(fields.secret.as_deref(), Some("S"));
    assert_eq!(fields.codes(), Iterable(Value::List(Vec::new())));
}

#[test]
fn a_confirmation_and_a_regeneration_carry_the_codes() {
    for fields in [
        AuthFields::of_confirmation(codes()),
        AuthFields::of_regeneration(codes()),
    ] {
        assert_eq!(fields.otpauth_uri, None);
        assert_eq!(fields.secret, None);
        assert_eq!(
            fields.codes(),
            Iterable(Value::List(vec![
                Value::String("AAAA-0000".to_owned()),
                Value::String("AAAA-0001".to_owned()),
            ]))
        );
    }
    assert_eq!(
        AuthFields::of_confirmation(codes()).raw_id,
        "auth-confirm-two-factor"
    );
    assert_eq!(
        AuthFields::of_regeneration(codes()).raw_id,
        "auth-regenerate-recovery-codes"
    );
}

#[test]
fn the_success_payload_carries_nothing() {
    let fields = AuthFields::success();

    assert_eq!(fields.raw_id, "auth-success");
    assert_eq!(fields.iri().as_str(), "/api/auth_payloads/auth-success");
    assert_eq!(fields.recovery_codes.len(), 0);
}

#[test]
fn a_payload_echoes_the_client_mutation_id_and_holds_its_data() {
    let setup = SetupTwoFactorUserPayload::of(AuthFields::success(), Some("m".to_owned()));
    let confirm = ConfirmTwoFactorUserPayload::of(AuthFields::success(), None);
    let disable = DisableTwoFactorUserPayload::of(AuthFields::success(), None);
    let regenerate = RegenerateRecoveryCodesUserPayload::of(AuthFields::success(), None);

    assert_eq!(setup.client_mutation_id.as_deref(), Some("m"));
    assert_eq!(setup.user.unwrap().0, AuthFields::success());
    assert!(confirm.user.is_some() && disable.user.is_some() && regenerate.user.is_some());
}

#[test]
fn the_debug_form_hides_the_secrets() {
    let fields = AuthFields {
        raw_id: "auth-setup-two-factor",
        otpauth_uri: Some("otpauth://SECRETURI".to_owned()),
        secret: Some("SECRETVALUE".to_owned()),
        recovery_codes: codes(),
    };

    let shown = format!("{fields:?}");

    assert!(!shown.contains("SECRET"));
    assert!(!shown.contains("AAAA"));
}
