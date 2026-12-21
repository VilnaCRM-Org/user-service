use rstest::rstest;
use serde_json::{Value, json};

use super::*;
use crate::jwt::fixtures::{
    AUDIENCE, ISSUER, NOW, NOW_SECONDS, SESSION_ID, USER_ID, claims, set, with,
};

fn check(payload: &Value) -> Result<Principal, AccessTokenRejection> {
    principal(
        payload,
        &Expectation {
            issuer: ISSUER,
            audience: AUDIENCE,
            now: NOW_SECONDS,
        },
    )
}

#[test]
fn a_first_party_token_gives_its_subject_session_and_roles() {
    let principal = check(&claims()).expect("accepted");

    assert_eq!(principal.subject(), USER_ID);
    assert_eq!(principal.session_id(), Some(SESSION_ID));
    assert_eq!(principal.roles(), ["ROLE_USER".to_owned()]);
}

#[test]
fn a_payload_that_is_no_object_is_an_invalid_token() {
    assert_eq!(check(&json!(5)), Err(AccessTokenRejection::Invalid));
    assert_eq!(check(&json!("text")), Err(AccessTokenRejection::Invalid));
}

#[test]
fn a_payload_that_is_a_list_has_no_claims() {
    assert_eq!(check(&json!([1])), Err(AccessTokenRejection::InvalidClaims));
}

#[test]
fn extra_claims_are_ignored() {
    assert!(check(&with("custom_field", Some(json!("value")))).is_ok());
}

#[rstest]
#[case::missing_nbf("nbf", None)]
#[case::missing_exp("exp", None)]
#[case::nbf_as_text("nbf", Some(json!("1800000000")))]
#[case::exp_as_float("exp", Some(json!(1_800_000_900.5)))]
#[case::future_nbf("nbf", Some(json!(1_800_000_001_u64)))]
#[case::exp_is_now("exp", Some(json!(1_800_000_000_u64)))]
#[case::expired("exp", Some(json!(1_799_999_999_u64)))]
#[case::wrong_issuer("iss", Some(json!("wrong-issuer")))]
#[case::issuer_as_array("iss", Some(json!([ISSUER])))]
#[case::missing_issuer("iss", None)]
#[case::wrong_audience("aud", Some(json!("wrong-audience")))]
#[case::missing_audience("aud", None)]
#[case::audience_as_number("aud", Some(json!(42)))]
#[case::empty_audience_list("aud", Some(json!([])))]
#[case::audience_list_with_a_number("aud", Some(json!([AUDIENCE, 123])))]
#[case::audience_list_with_an_empty_name("aud", Some(json!([AUDIENCE, ""])))]
#[case::audience_list_without_ours("aud", Some(json!(["other", "another"])))]
#[case::roles_without_a_session("sid", None)]
#[case::roles_with_a_null_session("sid", Some(Value::Null))]
#[case::empty_session("sid", Some(json!("")))]
#[case::session_as_number("sid", Some(json!(7)))]
#[case::missing_subject("sub", None)]
#[case::empty_subject("sub", Some(json!("")))]
#[case::subject_as_number("sub", Some(json!(1)))]
#[case::empty_roles("roles", Some(json!([])))]
#[case::roles_as_text("roles", Some(json!("ROLE_USER")))]
#[case::null_roles("roles", Some(Value::Null))]
#[case::role_as_number("roles", Some(json!(["ROLE_USER", 1])))]
#[case::empty_role("roles", Some(json!(["ROLE_USER", ""])))]
fn a_broken_claim_is_refused_with_the_claims_message(
    #[case] name: &str,
    #[case] value: Option<Value>,
) {
    assert_eq!(
        check(&with(name, value)),
        Err(AccessTokenRejection::InvalidClaims)
    );
}

#[test]
fn nbf_equal_to_now_is_accepted() {
    assert!(check(&with("nbf", Some(json!(NOW)))).is_ok());
}

#[test]
fn an_array_audience_that_holds_ours_is_accepted() {
    assert!(check(&with("aud", Some(json!(["other", AUDIENCE])))).is_ok());
}

#[test]
fn a_token_without_roles_is_a_user_and_needs_no_session() {
    let payload = set(with("roles", None), "sid", None);

    let principal = check(&payload).expect("accepted");

    assert_eq!(principal.roles(), ["ROLE_USER".to_owned()]);
    assert_eq!(principal.session_id(), None);
}

#[test]
fn a_token_with_a_null_session_and_no_roles_has_no_session() {
    let payload = set(with("roles", None), "sid", Some(Value::Null));

    assert_eq!(check(&payload).expect("accepted").session_id(), None);
}

#[test]
fn a_client_token_names_its_subject_by_client_id() {
    let payload = set(with("client_id", Some(json!("client-1"))), "sub", None);

    assert_eq!(check(&payload).expect("accepted").subject(), "client-1");
}

#[test]
fn an_empty_sub_falls_back_to_client_id() {
    let payload = set(
        with("sub", Some(json!(""))),
        "client_id",
        Some(json!("client-1")),
    );

    assert_eq!(check(&payload).expect("accepted").subject(), "client-1");
}

#[test]
fn duplicate_roles_are_dropped_in_the_order_given() {
    let payload = with(
        "roles",
        Some(json!(["ROLE_SERVICE", "ROLE_USER", "ROLE_SERVICE"])),
    );

    let principal = check(&payload).expect("accepted");

    assert_eq!(
        principal.roles(),
        ["ROLE_SERVICE".to_owned(), "ROLE_USER".to_owned()]
    );
}

#[test]
fn roles_given_as_an_object_use_its_values() {
    let payload = with("roles", Some(json!({"a": "ROLE_SERVICE"})));

    assert_eq!(
        check(&payload).expect("accepted").roles(),
        ["ROLE_SERVICE".to_owned()]
    );
}

#[test]
fn time_is_judged_before_issuer_and_audience() {
    let payload = set(with("iss", Some(json!("wrong"))), "exp", None);

    assert_eq!(check(&payload), Err(AccessTokenRejection::InvalidClaims));
}

#[test]
fn the_scopes_claim_gives_the_scopes_without_duplicates_blanks_and_non_strings() {
    let payload = with(
        "scopes",
        Some(json!(["email", "users:create", "email", "", 7, null])),
    );

    let principal = check(&payload).expect("accepted");

    assert_eq!(
        principal.scopes(),
        ["email".to_owned(), "users:create".to_owned()]
    );
    assert!(principal.has_scope("users:create"));
}

#[rstest]
#[case(None)]
#[case(Some(json!("users:create")))]
#[case(Some(json!({"scope": "users:create"})))]
#[case(Some(json!(null)))]
fn a_token_without_a_list_of_scopes_holds_none(#[case] claim: Option<Value>) {
    let principal = check(&with("scopes", claim)).expect("accepted");

    assert_eq!(principal.scopes(), Vec::<String>::new());
    assert!(!principal.has_scope("users:create"));
}
