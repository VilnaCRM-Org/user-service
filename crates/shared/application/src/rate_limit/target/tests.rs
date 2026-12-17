use super::Target;

#[test]
fn a_key_names_its_kind_and_its_value() {
    assert_eq!(Target::ip("signin_ip", "10.0.0.1").key, "ip:10.0.0.1");
    assert_eq!(Target::user("user_update", "42").key, "user:42");
    assert_eq!(Target::email("signin_email", "a@b.c").key, "email:a@b.c");
    assert_eq!(Target::client("oauth_token", "app").key, "client:app");
    assert_eq!(Target::ip("signin_ip", "10.0.0.1").limiter, "signin_ip");
}
