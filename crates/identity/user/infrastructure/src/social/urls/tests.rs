use rstest::rstest;
use user_domain::social::SocialProvider;

use super::{Application, ProviderUrls, authorization_url, encode, scope_separator, scopes};

const APP: Application<'static> = Application {
    client_id: "the client",
    redirect_uri: "https://api.example.com/api/auth/social/github/callback",
};

#[test]
fn github_follows_the_php_parameter_order() {
    let url = authorization_url(
        SocialProvider::Github,
        "https://github.com/login/oauth/authorize",
        APP,
        "state-1",
        "challenge_2",
    );
    assert_eq!(
        url,
        "https://github.com/login/oauth/authorize?state=state-1&scope=user%3Aemail\
         &code_challenge=challenge_2&code_challenge_method=S256&response_type=code\
         &approval_prompt=auto&redirect_uri=https%3A%2F%2Fapi.example.com%2Fapi%2Fauth%2Fsocial%2Fgithub%2Fcallback\
         &client_id=the%20client"
    );
}

#[test]
fn google_joins_its_scopes_with_a_space_and_has_no_approval_prompt() {
    let url = authorization_url(
        SocialProvider::Google,
        "https://g.example/auth",
        APP,
        "s",
        "c",
    );
    assert!(url.contains("&scope=openid%20email%20profile&"));
    assert!(!url.contains("approval_prompt"));
    assert!(url.ends_with("&client_id=the%20client"));
}

#[test]
fn facebook_and_twitter_keep_the_approval_prompt() {
    for provider in [SocialProvider::Facebook, SocialProvider::Twitter] {
        let url = authorization_url(provider, "https://p.example/auth", APP, "s", "c");
        assert!(url.contains("&approval_prompt=auto&"), "{provider}");
    }
}

#[test]
fn a_base_with_a_query_gets_an_ampersand() {
    let url = authorization_url(
        SocialProvider::Github,
        "https://p.example/a?x=1",
        APP,
        "s",
        "c",
    );
    assert!(url.starts_with("https://p.example/a?x=1&state=s&"));
}

#[rstest]
#[case(SocialProvider::Github, &["user:email"], ",")]
#[case(SocialProvider::Google, &["openid", "email", "profile"], " ")]
#[case(SocialProvider::Facebook, &["email"], ",")]
#[case(SocialProvider::Twitter, &["tweet.read", "users.email", "users.read"], " ")]
fn the_scopes_and_separators_are_the_php_ones(
    #[case] provider: SocialProvider,
    #[case] expected: &[&str],
    #[case] separator: &str,
) {
    assert_eq!(scopes(provider), expected);
    assert_eq!(scope_separator(provider), separator);
}

#[test]
fn encoding_is_rfc_3986() {
    assert_eq!(encode("AZaz09-._~"), "AZaz09-._~");
    assert_eq!(encode("a b+c/d:e*é"), "a%20b%2Bc%2Fd%3Ae%2A%C3%A9");
    assert_eq!(encode(""), "");
}

#[test]
fn production_endpoints_are_the_providers_own() {
    let github = ProviderUrls::production(SocialProvider::Github, "v19.0");
    assert_eq!(github.userinfo, "https://api.github.com/user");
    assert_eq!(
        github.emails.as_deref(),
        Some("https://api.github.com/user/emails")
    );
    let google = ProviderUrls::production(SocialProvider::Google, "v19.0");
    assert_eq!(google.token, "https://oauth2.googleapis.com/token");
    assert_eq!(google.emails, None);
    let facebook = ProviderUrls::production(SocialProvider::Facebook, "v19.0");
    assert_eq!(
        facebook.authorization,
        "https://www.facebook.com/v19.0/dialog/oauth"
    );
    assert_eq!(
        facebook.token,
        "https://graph.facebook.com/v19.0/oauth/access_token"
    );
    assert_eq!(facebook.userinfo, "https://graph.facebook.com/v19.0/me");
    let twitter = ProviderUrls::production(SocialProvider::Twitter, "v19.0");
    assert_eq!(
        twitter.authorization,
        "https://twitter.com/i/oauth2/authorize"
    );
    assert_eq!(twitter.token, "https://api.twitter.com/2/oauth2/token");
    assert!(
        twitter
            .userinfo
            .ends_with("user.fields=id,name,username,profile_image_url,confirmed_email")
    );
}

#[test]
fn local_endpoints_hang_under_the_base() {
    let github = ProviderUrls::under(SocialProvider::Github, "http://127.0.0.1:9/");
    assert_eq!(github.authorization, "http://127.0.0.1:9/authorize");
    assert_eq!(github.token, "http://127.0.0.1:9/token");
    assert_eq!(github.userinfo, "http://127.0.0.1:9/userinfo");
    assert_eq!(github.emails.as_deref(), Some("http://127.0.0.1:9/emails"));
    assert_eq!(
        ProviderUrls::under(SocialProvider::Google, "http://h").emails,
        None
    );
}

#[test]
fn a_stand_in_serves_every_provider_under_its_own_path() {
    let github = ProviderUrls::sandbox(SocialProvider::Github, "http://stub:8080/");
    assert_eq!(github.authorization, "http://stub:8080/github/authorize");
    assert_eq!(github.token, "http://stub:8080/github/token");
    assert_eq!(github.userinfo, "http://stub:8080/github/userinfo");
    assert_eq!(
        github.emails.as_deref(),
        Some("http://stub:8080/github/emails")
    );
    let twitter = ProviderUrls::sandbox(SocialProvider::Twitter, "http://stub:8080");
    assert_eq!(twitter.token, "http://stub:8080/twitter/token");
    assert_eq!(twitter.emails, None);
}
