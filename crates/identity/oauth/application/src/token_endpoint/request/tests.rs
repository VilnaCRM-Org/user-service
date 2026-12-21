use super::*;

const JSON: Option<&str> = Some("application/json");
const FORM: Option<&str> = Some("application/x-www-form-urlencoded");

fn text(value: &str) -> Parameter {
    Parameter::Text(value.to_owned())
}

#[test]
fn a_json_body_gives_php_scalars_as_text_and_arrays_as_other() {
    let request = TokenRequest::parse(
        JSON,
        br#"{"grant_type":"client_credentials","client_id":"a","n":1,"f":2.0,"g":1.5,"yes":true,"no":false,"null":null,"list":[1]}"#,
        None,
    );

    assert_eq!(request.grant_type(), Some("client_credentials"));
    assert_eq!(request.parameter("client_id"), Some(&text("a")));
    assert_eq!(request.parameter("n"), Some(&text("1")));
    assert_eq!(request.parameter("f"), Some(&text("2")));
    assert_eq!(request.parameter("g"), Some(&text("1.5")));
    assert_eq!(request.parameter("yes"), Some(&text("1")));
    assert_eq!(request.parameter("no"), Some(&text("")));
    assert_eq!(request.parameter("list"), Some(&Parameter::Other));
    assert_eq!(request.parameter("null"), None);
}

#[test]
fn a_json_content_type_is_found_in_any_case_with_parameters() {
    let request = TokenRequest::parse(
        Some("Application/JSON; charset=utf-8"),
        br#"{"grant_type":"x"}"#,
        None,
    );

    assert_eq!(request.grant_type(), Some("x"));
}

#[test]
fn a_form_body_is_decoded() {
    let request = TokenRequest::parse(
        FORM,
        b"grant_type=client_credentials&scope=email+profile&client_id=a%20b&client_id=c",
        None,
    );

    assert_eq!(request.grant_type(), Some("client_credentials"));
    assert_eq!(request.parameter("scope"), Some(&text("email profile")));
    assert_eq!(request.parameter("client_id"), Some(&text("c")));
}

#[test]
fn a_form_array_is_no_text() {
    let request = TokenRequest::parse(FORM, b"scope[]=email&grant_type=x", None);

    assert_eq!(request.parameter("scope"), Some(&Parameter::Other));
    assert_eq!(
        request.text("scope"),
        Err(OAuthError::invalid_request("scope"))
    );
}

#[test]
fn a_body_without_a_content_type_is_a_form() {
    let request = TokenRequest::parse(None, b"grant_type=x", None);

    assert_eq!(request.grant_type(), Some("x"));
}

#[test]
fn a_json_body_that_is_no_object_has_no_parameters() {
    for body in [&b"[1]"[..], b"nonsense", b"", b"\"text\""] {
        let request = TokenRequest::parse(JSON, body, None);

        assert_eq!(request.grant_type(), None);
        assert_eq!(request.parameter("client_id"), None);
    }
}

#[test]
fn a_grant_type_that_is_no_text_is_none() {
    let request = TokenRequest::parse(JSON, br#"{"grant_type":[1]}"#, None);

    assert_eq!(request.grant_type(), None);
}

#[test]
fn the_text_of_a_parameter_is_absent_text_or_an_error() {
    let request = TokenRequest::parse(JSON, br#"{"a":"x","b":{"c":1}}"#, None);

    assert_eq!(request.text("a"), Ok(Some("x")));
    assert_eq!(request.text("missing"), Ok(None));
    assert_eq!(request.text("b"), Err(OAuthError::invalid_request("b")));
}

#[test]
fn basic_credentials_are_split_at_the_first_colon() {
    let request = TokenRequest::parse(None, b"", Some("Basic YTpiOmM="));

    assert_eq!(request.basic_credentials(), Some(("a", "b:c")));
}

#[test]
fn the_basic_scheme_is_matched_in_any_case() {
    let request = TokenRequest::parse(None, b"", Some("bAsIc Q2xpZW50Q3JlZElkOnNlY3JldA=="));

    assert_eq!(
        request.basic_credentials(),
        Some(("ClientCredId", "secret"))
    );
}

#[test]
fn a_header_that_is_no_basic_credential_is_ignored() {
    for header in [
        "Bearer abc",
        "Basic",
        "Basic ",
        "Basic !!!",
        "Basic Q2xpZW50Q3JlZElk",
        "Basicx Q2xpZW50Q3JlZElkOnNlY3JldA==",
        "é",
    ] {
        let request = TokenRequest::parse(None, b"", Some(header));

        assert_eq!(request.basic_credentials(), None, "{header}");
    }
}

#[test]
fn a_request_without_a_header_has_no_credentials() {
    assert_eq!(TokenRequest::default().basic_credentials(), None);
}

#[test]
fn a_blank_parameter_is_absent_and_a_value_is_trimmed() {
    let request = TokenRequest::parse(JSON, br#"{"a":"  x ","b":"  ","c":[1]}"#, None);

    assert_eq!(request.trimmed("a"), Ok(Some("x")));
    assert_eq!(request.trimmed("b"), Ok(None));
    assert_eq!(request.trimmed("missing"), Ok(None));
    assert_eq!(request.trimmed("c"), Err(OAuthError::invalid_request("c")));
}

#[test]
fn a_basic_header_without_a_user_is_no_credentials() {
    let request = TokenRequest::parse(JSON, b"{}", Some("Basic OnNlY3JldA=="));

    assert_eq!(request.basic_credentials(), None);
}

#[test]
fn a_float_of_one_quadrillion_keeps_its_float_text_but_a_smaller_whole_float_loses_its_fraction() {
    let request = TokenRequest::parse(JSON, br#"{"grant_type":"x","big":1e15,"small":1e14}"#, None);

    assert_eq!(request.parameter("big"), Some(&text("1000000000000000.0")));
    assert_eq!(request.parameter("small"), Some(&text("100000000000000")));
}
