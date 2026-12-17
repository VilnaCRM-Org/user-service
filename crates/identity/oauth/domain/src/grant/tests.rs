use rstest::rstest;

use super::{Grant, UnsupportedGrant};

#[rstest]
#[case("authorization_code", Grant::AuthorizationCode)]
#[case("client_credentials", Grant::ClientCredentials)]
#[case("refresh_token", Grant::RefreshToken)]
fn a_wire_name_parses_and_prints_back(#[case] name: &str, #[case] grant: Grant) {
    assert_eq!(Grant::parse(name).unwrap(), grant);
    assert_eq!(grant.as_str(), name);
    assert_eq!(grant.to_string(), name);
}

#[rstest]
#[case::password("password")]
#[case::implicit("implicit")]
#[case::unknown("invalidGrant")]
#[case::upper_case("Client_Credentials")]
#[case::empty("")]
fn every_other_name_is_unsupported(#[case] name: &str) {
    let error = Grant::parse(name).unwrap_err();

    assert_eq!(
        error,
        UnsupportedGrant {
            value: name.to_owned()
        }
    );
    assert_eq!(
        error.to_string(),
        format!("`{name}` is not a supported grant type")
    );
}
