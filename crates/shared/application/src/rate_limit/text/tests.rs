use rstest::rstest;

use super::{form_pairs, form_value, percent_decode};

#[rstest]
#[case("/api/users/%31%32", "/api/users/12")]
#[case("/api/a+b", "/api/a+b")]
#[case("/api/%zz%4", "/api/%zz%4")]
#[case("/api/%E2%82%AC", "/api/€")]
#[case("", "")]
fn a_path_is_percent_decoded_like_php_rawurldecode(#[case] raw: &str, #[case] decoded: &str) {
    assert_eq!(percent_decode(raw), decoded);
}

#[test]
fn a_form_is_split_into_decoded_pairs_in_order() {
    assert_eq!(
        form_pairs("email=a%40b.c&name=J+D&flag&&x="),
        [
            ("email".to_owned(), "a@b.c".to_owned()),
            ("name".to_owned(), "J D".to_owned()),
            ("flag".to_owned(), String::new()),
            ("x".to_owned(), String::new()),
        ]
    );
}

#[test]
fn the_first_value_of_a_name_wins() {
    assert_eq!(form_value("a=1&a=2", "a").as_deref(), Some("1"));
    assert_eq!(form_value("a=1", "b"), None);
}

#[rstest]
#[case("", Some(""))]
#[case("Zg==", Some("f"))]
#[case("Zg", Some("f"))]
#[case("Zm8=", Some("fo"))]
#[case("Zm9v", Some("foo"))]
#[case("Zm9vYg==", Some("foob"))]
#[case("d2ViOnNlY3JldA==", Some("web:secret"))]
#[case("+/+/", Some("\u{fb}\u{ff}\u{bf}"))]
#[case("Zg===", None)]
#[case("Z", None)]
#[case("Zm9v!", None)]
#[case("Zm=9", None)]
#[case("Zm 9", None)]
fn standard_base64_is_decoded_strictly(#[case] text: &str, #[case] expected: Option<&str>) {
    let decoded = super::base64_decode(text);

    assert_eq!(
        decoded.map(|bytes| bytes
            .iter()
            .map(|byte| char::from(*byte))
            .collect::<String>()),
        expected.map(str::to_owned)
    );
}
