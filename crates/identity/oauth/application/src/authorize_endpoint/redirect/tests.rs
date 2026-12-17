use super::*;

#[test]
fn a_query_is_encoded_as_php_encodes_it() {
    let query = build_query(&[
        ("error", Some("access_denied")),
        ("hint", Some("The user denied the request")),
        ("tilde", Some("~/é")),
        ("skipped", None),
    ]);

    assert_eq!(
        query,
        "error=access_denied&hint=The+user+denied+the+request&tilde=%7E%2F%C3%A9"
    );
}

#[test]
fn a_redirect_uri_takes_a_question_mark_or_an_ampersand() {
    assert_eq!(
        make_redirect_uri("https://example.com", &[("state", None)]),
        "https://example.com?"
    );
    assert_eq!(
        make_redirect_uri("https://example.com/cb?a=1", &[("code", Some("x y"))]),
        "https://example.com/cb?a=1&code=x+y"
    );
}

#[test]
fn an_error_location_continues_the_base_uri() {
    let payload = [("error", Some("access_denied"))];

    assert_eq!(
        error_location("https://example.com?", &payload),
        "https://example.com?&error=access_denied"
    );
    assert_eq!(
        error_location("https://example.com", &payload),
        "https://example.com?error=access_denied"
    );
    assert_eq!(
        error_location("https://example.com/#frag?", &payload),
        "https://example.com/#frag?&error=access_denied"
    );
    assert_eq!(
        error_location("https://example.com/#frag", &payload),
        "https://example.com/#frag&error=access_denied"
    );
}
