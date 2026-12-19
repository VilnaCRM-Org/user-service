use rstest::rstest;

use super::{Scope, UnknownScope};

#[rstest]
#[case("email", Scope::Email)]
#[case("profile", Scope::Profile)]
fn a_name_parses_and_prints_back(#[case] name: &str, #[case] scope: Scope) {
    assert_eq!(Scope::parse(name).unwrap(), scope);
    assert_eq!(scope.as_str(), name);
    assert_eq!(scope.to_string(), name);
}

#[test]
fn an_unknown_name_is_rejected() {
    let error = Scope::parse("admin").unwrap_err();

    assert_eq!(
        error,
        UnknownScope {
            value: "admin".to_owned()
        }
    );
    assert_eq!(error.to_string(), "`admin` is not a known scope");
}

#[test]
fn a_request_without_scopes_gets_email() {
    assert_eq!(Scope::DEFAULT, [Scope::Email]);
}
