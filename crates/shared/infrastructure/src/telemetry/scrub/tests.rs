use rstest::rstest;
use serde_json::json;

use super::{REDACTED, is_sensitive_key, scrub_emails, scrub_map, scrub_value};

#[rstest]
#[case("email", true)]
#[case("password", true)]
#[case("token", true)]
#[case("code", true)]
#[case("secret", true)]
#[case("authorization", true)]
#[case("Authorization", true)]
#[case("access_token", true)]
#[case("user.email", true)]
#[case("newPassword", true)]
#[case("client_secret", true)]
#[case("recovery_code", true)]
#[case("twoFactorCode", true)]
#[case("http.response.status_code", false)]
#[case("error_code", false)]
#[case("exit_code", false)]
#[case("request_id", false)]
#[case("trace_id", false)]
#[case("message", false)]
#[case("barcode", false)]
fn classifies_keys(#[case] key: &str, #[case] sensitive: bool) {
    assert_eq!(is_sensitive_key(key), sensitive);
}

#[rstest]
#[case::plain(
    "signed in as john.doe+tag@example.com now",
    "signed in as [REDACTED] now"
)]
#[case::sentence_end("mail to a@b.co.", "mail to [REDACTED].")]
#[case::two("a@b.co and c@d.org", "[REDACTED] and [REDACTED]")]
#[case::no_address("nothing here", "nothing here")]
#[case::lonely_at("a @ b", "a @ b")]
#[case::no_local_part("@example.com", "@example.com")]
#[case::no_tld("user@localhost", "user@localhost")]
#[case::empty_label("a@.com", "a@.com")]
#[case::trailing_at("end@", "end@")]
#[case::at_the_start("a@b.co tail", "[REDACTED] tail")]
fn scrubs_addresses_in_text(#[case] text: &str, #[case] expected: &str) {
    assert_eq!(scrub_emails(text), expected);
}

#[test]
fn scrubs_nested_values_by_key_and_by_content() {
    let value = json!({
        "user": {"email": "a@b.co", "id": 7},
        "tokens": [{"token": "abc"}, "mail me at x@y.zz"],
        "password": null,
        "status": 200,
    });

    let scrubbed = scrub_value(value);

    assert_eq!(
        scrubbed,
        json!({
            "user": {"email": REDACTED, "id": 7},
            "tokens": [{"token": REDACTED}, "mail me at [REDACTED]"],
            "password": REDACTED,
            "status": 200,
        })
    );
}

#[test]
fn scrubs_a_map() {
    let json::Value::Object(members) = json!({"secret": "s", "name": "n"}) else {
        panic!("an object");
    };

    let scrubbed = scrub_map(members);

    assert_eq!(scrubbed["secret"], REDACTED);
    assert_eq!(scrubbed["name"], "n");
}

use serde_json as json;
