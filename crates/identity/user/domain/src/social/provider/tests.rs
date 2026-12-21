use rstest::rstest;

use super::SocialProvider;

#[rstest]
#[case("github", Some(SocialProvider::Github))]
#[case("google", Some(SocialProvider::Google))]
#[case("facebook", Some(SocialProvider::Facebook))]
#[case("twitter", Some(SocialProvider::Twitter))]
#[case("GitHub", None)]
#[case(" github", None)]
#[case("linkedin", None)]
#[case("", None)]
fn parse_is_exact(#[case] name: &str, #[case] expected: Option<SocialProvider>) {
    assert_eq!(SocialProvider::parse(name), expected);
}

#[rstest]
#[case(" GitHub ", Some(SocialProvider::Github))]
#[case("GOOGLE", Some(SocialProvider::Google))]
#[case("twitter", Some(SocialProvider::Twitter))]
#[case("  ", None)]
#[case("x", None)]
fn from_input_trims_and_lowercases(#[case] input: &str, #[case] expected: Option<SocialProvider>) {
    assert_eq!(SocialProvider::from_input(input), expected);
}

#[test]
fn names_round_trip_and_display() {
    for provider in SocialProvider::ALL {
        assert_eq!(SocialProvider::parse(provider.as_str()), Some(provider));
        assert_eq!(provider.to_string(), provider.as_str());
    }
}

#[rstest]
#[case(SocialProvider::Github, true, false)]
#[case(SocialProvider::Google, true, false)]
#[case(SocialProvider::Facebook, false, true)]
#[case(SocialProvider::Twitter, false, true)]
fn the_policy_flags_follow_php(
    #[case] provider: SocialProvider,
    #[case] verified: bool,
    #[case] extra_call: bool,
) {
    assert_eq!(provider.email_always_verified(), verified);
    assert_eq!(provider.requires_extra_profile_call(), extra_call);
}

#[test]
fn the_registration_order_is_the_php_one() {
    let names: Vec<_> = SocialProvider::ALL.iter().map(|p| p.as_str()).collect();
    assert_eq!(names, ["github", "google", "facebook", "twitter"]);
}
