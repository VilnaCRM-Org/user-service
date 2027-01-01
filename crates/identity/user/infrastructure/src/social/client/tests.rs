use std::sync::Arc;
use std::time::Duration;

use oauth2::url::form_urlencoded;
use rstest::rstest;
use serde_json::json;
use test_support::provider_server::{ProviderServer, Reply};
use user_domain::social::{
    SocialFlowError, SocialProfile, SocialProvider, SocialProviderClient as _,
};

use oauth2::RequestTokenError;
use oauth2::basic::BasicErrorResponse;
use test_support::log::LogRecorder;

use super::{
    InvalidProviderSettings, OAuthProviderClient, ProviderCredentials, app_secret_proof,
    failure_kind,
};
use crate::social::http::{HttpBudget, ProviderHttp};
use crate::social::urls::ProviderUrls;

/// The longest a test of the calls may take. The provider server repeats its last reply for ever, so
/// a call that is repeated without a bound fails its test then and does not hang it.
const TEST_LIMIT: Duration = Duration::from_secs(10);

const TOKEN_OK: &str = r#"{"access_token":"the-token","token_type":"bearer","expires_in":3600}"#;

fn credentials(provider: SocialProvider) -> ProviderCredentials {
    ProviderCredentials {
        client_id: format!("{provider}-id"),
        client_secret: format!("{provider}-secret"),
        redirect_uri: format!("https://api.example.com/api/auth/social/{provider}/callback"),
    }
}

fn http(max_retries: u32) -> Arc<ProviderHttp> {
    Arc::new(
        ProviderHttp::new(HttpBudget {
            connect_timeout: Duration::from_millis(500),
            timeout: Duration::from_millis(400),
            max_retries,
            retry_base_delay: Duration::from_millis(1),
        })
        .unwrap(),
    )
}

fn client_with(provider: SocialProvider, urls: ProviderUrls, retries: u32) -> OAuthProviderClient {
    OAuthProviderClient::new(provider, credentials(provider), urls, http(retries)).unwrap()
}

fn at(provider: SocialProvider) -> (ProviderServer, OAuthProviderClient) {
    let server = ProviderServer::start();
    let urls = ProviderUrls::under(provider, &server.base_url());
    let client = client_with(provider, urls, 1);
    (server, client)
}

#[test]
fn the_authorization_url_is_built_from_the_endpoint_and_the_application() {
    let client = client_with(
        SocialProvider::Github,
        ProviderUrls::production(SocialProvider::Github, "v19.0"),
        0,
    );
    let url = client.authorization_url("st", "ch");
    assert!(url.starts_with("https://github.com/login/oauth/authorize?state=st&scope=user%3Aemail&code_challenge=ch&code_challenge_method=S256&response_type=code&approval_prompt=auto&redirect_uri="));
    assert!(url.ends_with("&client_id=github-id"));
    assert_eq!(client.provider(), SocialProvider::Github);
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn the_code_is_exchanged_with_the_verifier_in_the_body() {
    let (server, client) = at(SocialProvider::Google);
    server.script_token(vec![Reply::json(200, TOKEN_OK)]);

    let token = client
        .exchange_code("the-code", "the-verifier")
        .await
        .unwrap();

    assert_eq!(token, "the-token");
    let request = &server.requests_to("/token")[0];
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.form("grant_type").as_deref(),
        Some("authorization_code")
    );
    assert_eq!(request.form("code").as_deref(), Some("the-code"));
    assert_eq!(
        request.form("code_verifier").as_deref(),
        Some("the-verifier")
    );
    assert_eq!(request.form("client_id").as_deref(), Some("google-id"));
    assert_eq!(
        request.form("client_secret").as_deref(),
        Some("google-secret")
    );
    assert_eq!(
        request.form("redirect_uri").as_deref(),
        Some("https://api.example.com/api/auth/social/google/callback")
    );
    assert_eq!(request.header("authorization"), None);
    assert_eq!(request.header("accept"), Some("application/json"));
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn twitter_sends_its_credentials_in_a_basic_header_besides_the_body() {
    let (server, client) = at(SocialProvider::Twitter);
    server.script_token(vec![Reply::json(200, TOKEN_OK)]);

    client.exchange_code("c", "v").await.unwrap();

    let request = &server.requests_to("/token")[0];
    assert_eq!(
        request.header("authorization"),
        Some("Basic dHdpdHRlci1pZDp0d2l0dGVyLXNlY3JldA==")
    );
    assert_eq!(request.form("client_id").as_deref(), Some("twitter-id"));
    assert_eq!(
        request.form("client_secret").as_deref(),
        Some("twitter-secret")
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_provider_that_refuses_or_garbles_the_exchange_is_unavailable_without_its_message() {
    let (server, client) = at(SocialProvider::Github);
    let bodies = [
        (
            400,
            r#"{"error":"bad_verification_code","error_description":"secret host.internal"}"#,
        ),
        (200, r#"{"error":"bad_verification_code"}"#),
        (200, "access_token=a&token_type=bearer"),
        (200, "<html>"),
        (200, "{}"),
        (502, ""),
    ];
    for (status, body) in bodies {
        server.script_token(vec![Reply::json(status, body)]);
        let error = client.exchange_code("c", "v").await.unwrap_err();
        assert_eq!(
            error,
            SocialFlowError::ProviderUnavailable,
            "{status} {body}"
        );
        assert!(!error.detail().contains("host.internal"));
    }
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_slow_provider_makes_the_exchange_unavailable() {
    let (server, client) = at(SocialProvider::Facebook);
    server.script_token(vec![
        Reply::json(200, TOKEN_OK).after(Duration::from_millis(1500)),
    ]);

    assert_eq!(
        client.exchange_code("c", "v").await,
        Err(SocialFlowError::ProviderUnavailable)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_provider_that_cannot_be_reached_makes_the_exchange_unavailable() {
    let urls = ProviderUrls::under(SocialProvider::Github, "http://127.0.0.1:1");
    let client = client_with(SocialProvider::Github, urls, 1);

    assert_eq!(
        client.exchange_code("c", "v").await,
        Err(SocialFlowError::ProviderUnavailable)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_server_error_of_the_exchange_is_repeated_once() {
    let (server, client) = at(SocialProvider::Google);
    server.script_token(vec![Reply::json(500, "{}"), Reply::json(200, TOKEN_OK)]);

    assert_eq!(client.exchange_code("c", "v").await.unwrap(), "the-token");
    assert_eq!(server.requests_to("/token").len(), 2);
}

fn profile(id: &str, email: &str, name: &str, verified: bool) -> SocialProfile {
    SocialProfile {
        provider_id: id.to_owned(),
        email: email.to_owned(),
        name: name.to_owned(),
        email_verified: verified,
    }
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn google_is_read_with_a_bearer_token() {
    let (server, client) = at(SocialProvider::Google);
    server.script_userinfo(vec![Reply::json(
        200,
        &json!({"sub": "117", "email": "ada@example.com", "email_verified": true, "name": "Ada"})
            .to_string(),
    )]);

    assert_eq!(
        client.fetch_profile("tok").await,
        Ok(profile("117", "ada@example.com", "Ada", true))
    );
    assert_eq!(
        server.requests_to("/userinfo")[0].header("authorization"),
        Some("Bearer tok")
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn google_with_an_unverified_address_is_refused() {
    let (server, client) = at(SocialProvider::Google);
    server.script_userinfo(vec![Reply::json(
        200,
        r#"{"sub":"1","email":"a@b.c","email_verified":false}"#,
    )]);

    assert_eq!(
        client.fetch_profile("tok").await,
        Err(SocialFlowError::UnverifiedProviderEmail)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn github_reads_the_account_and_then_its_addresses() {
    let (server, client) = at(SocialProvider::Github);
    server.script_userinfo(vec![Reply::json(
        200,
        r#"{"id":583231,"login":"octocat","name":null}"#,
    )]);
    server.script_emails(vec![Reply::json(
        200,
        r#"[{"email":"o@example.com","primary":true,"verified":true}]"#,
    )]);

    assert_eq!(
        client.fetch_profile("tok").await,
        Ok(profile("583231", "o@example.com", "octocat", true))
    );
    let paths: Vec<_> = server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(paths, ["/userinfo", "/emails"]);
    assert_eq!(
        server.requests_to("/emails")[0].header("authorization"),
        Some("Bearer tok")
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn github_without_a_verified_primary_address_is_refused() {
    let (server, client) = at(SocialProvider::Github);
    server.script_userinfo(vec![Reply::json(200, r#"{"id":1}"#)]);
    server.script_emails(vec![Reply::json(200, "[]")]);

    assert_eq!(
        client.fetch_profile("tok").await,
        Err(SocialFlowError::UnverifiedProviderEmail)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn github_needs_its_address_endpoint() {
    let server = ProviderServer::start();
    let mut urls = ProviderUrls::under(SocialProvider::Github, &server.base_url());
    urls.emails = None;
    server.script_userinfo(vec![Reply::json(200, r#"{"id":1}"#)]);

    assert_eq!(
        client_with(SocialProvider::Github, urls, 0)
            .fetch_profile("t")
            .await,
        Err(SocialFlowError::ProviderUnavailable)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn facebook_sends_the_token_and_its_proof_in_the_query_and_marks_the_address_unverified() {
    let (server, client) = at(SocialProvider::Facebook);
    server.script_userinfo(vec![Reply::json(
        200,
        r#"{"id":"1234","name":"Mark","email":"m@example.com"}"#,
    )]);

    assert_eq!(
        client.fetch_profile("fb-token").await,
        Ok(profile("1234", "m@example.com", "Mark", false))
    );
    let request = &server.requests_to("/userinfo")[0];
    assert_eq!(request.header("authorization"), None);
    let query: Vec<(String, String)> = form_urlencoded::parse(request.query.as_bytes())
        .into_owned()
        .collect();
    let value = |name: &str| {
        query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(value("access_token").as_deref(), Some("fb-token"));
    assert_eq!(
        value("appsecret_proof"),
        Some(app_secret_proof("facebook-secret", "fb-token"))
    );
    assert_eq!(
        value("fields").as_deref(),
        Some(
            "id,name,first_name,last_name,email,hometown,picture.type(large){url,is_silhouette},gender,age_range"
        )
    );
}

#[test]
fn the_app_secret_proof_is_the_hmac_sha256_of_the_token() {
    assert_eq!(
        app_secret_proof("Jefe", "what do ya want for nothing?"),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn facebook_without_an_address_has_none() {
    let (server, client) = at(SocialProvider::Facebook);
    server.script_userinfo(vec![Reply::json(200, r#"{"id":"1","name":"M"}"#)]);

    assert_eq!(
        client.fetch_profile("t").await,
        Err(SocialFlowError::EmailUnavailable)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn facebook_with_an_endpoint_that_is_no_url_is_unavailable() {
    let mut urls = ProviderUrls::under(SocialProvider::Facebook, "http://127.0.0.1:1");
    urls.userinfo = "not a url".to_owned();

    assert_eq!(
        client_with(SocialProvider::Facebook, urls, 0)
            .fetch_provider_id("t")
            .await,
        Err(SocialFlowError::ProviderUnavailable)
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn twitter_reads_the_wrapped_account_with_a_bearer_token() {
    let (server, client) = at(SocialProvider::Twitter);
    server.script_userinfo(vec![Reply::json(
        200,
        r#"{"data":{"id":"2244994945","name":"X Dev","username":"xdev","confirmed_email":"x@example.com"}}"#,
    )]);

    assert_eq!(
        client.fetch_profile("tok").await,
        Ok(profile("2244994945", "x@example.com", "X Dev", false))
    );
    assert_eq!(
        server.requests_to("/userinfo")[0].header("authorization"),
        Some("Bearer tok")
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn only_the_identifier_is_read_when_no_address_is_needed() {
    let cases = [
        (SocialProvider::Google, r#"{"sub":"g-1"}"#, "g-1"),
        (SocialProvider::Github, r#"{"id":42}"#, "42"),
        (SocialProvider::Facebook, r#"{"id":"f-1"}"#, "f-1"),
        (SocialProvider::Twitter, r#"{"data":{"id":"t-1"}}"#, "t-1"),
    ];
    for (provider, body, id) in cases {
        let (server, client) = at(provider);
        server.script_userinfo(vec![Reply::json(200, body)]);
        assert_eq!(
            client.fetch_provider_id("t").await.as_deref(),
            Ok(id),
            "{provider}"
        );
        assert!(server.requests_to("/emails").is_empty(), "{provider}");
    }
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_provider_that_fails_the_read_is_unavailable() {
    let (server, client) = at(SocialProvider::Google);
    for reply in [
        Reply::json(401, r#"{"error":{"code":401,"message":"secret"}}"#),
        Reply::json(200, "not json"),
        Reply::json(200, r#"{"error":"boom"}"#),
        Reply::json(200, r#"{"email":"a@b.c"}"#),
    ] {
        server.script_userinfo(vec![reply]);
        assert_eq!(
            client.fetch_profile("t").await,
            Err(SocialFlowError::ProviderUnavailable)
        );
        assert_eq!(
            client.fetch_provider_id("t").await,
            Err(SocialFlowError::ProviderUnavailable)
        );
    }
}

#[test]
fn an_endpoint_or_redirect_that_is_no_url_is_refused() {
    let mut urls = ProviderUrls::production(SocialProvider::Github, "v19.0");
    urls.token = "no url".to_owned();
    let error = OAuthProviderClient::new(
        SocialProvider::Github,
        credentials(SocialProvider::Github),
        urls,
        http(0),
    )
    .unwrap_err();
    assert_eq!(error, InvalidProviderSettings::Url(SocialProvider::Github));

    let mut bad_redirect = credentials(SocialProvider::Google);
    bad_redirect.redirect_uri = "no url".to_owned();
    assert!(
        OAuthProviderClient::new(
            SocialProvider::Google,
            bad_redirect,
            ProviderUrls::production(SocialProvider::Google, "v19.0"),
            http(0),
        )
        .is_err()
    );
}

#[test]
fn the_debug_output_hides_the_client_secret() {
    let client = client_with(
        SocialProvider::Twitter,
        ProviderUrls::production(SocialProvider::Twitter, "v19.0"),
        0,
    );
    let text = format!("{client:?} {:?}", credentials(SocialProvider::Twitter));
    assert!(!text.contains("twitter-secret"));
    assert!(text.contains("twitter-id"));
}

#[test]
fn the_debug_output_of_a_client_names_its_provider_credentials_and_urls() {
    let client = client_with(
        SocialProvider::Twitter,
        ProviderUrls::production(SocialProvider::Twitter, "v19.0"),
        0,
    );

    let text = format!("{client:?}");

    assert!(text.starts_with("OAuthProviderClient { provider: Twitter, credentials: "));
    assert!(text.contains("twitter-id"));
    assert!(text.contains("urls: "));
    assert!(text.ends_with(", .. }"));
    assert!(!text.contains("twitter-secret"));
}

#[test]
fn a_failed_exchange_is_named_by_its_kind() {
    let refused: RequestTokenError<std::io::Error, BasicErrorResponse> =
        RequestTokenError::ServerResponse(
            serde_json::from_str(r#"{"error":"invalid_grant"}"#).unwrap(),
        );
    let transport: RequestTokenError<std::io::Error, BasicErrorResponse> =
        RequestTokenError::Request(std::io::Error::other("down"));
    let other: RequestTokenError<std::io::Error, BasicErrorResponse> =
        RequestTokenError::Other("odd".to_owned());

    assert_eq!(failure_kind(&refused), "server response");
    assert_eq!(failure_kind(&transport), "request");
    assert_eq!(failure_kind(&other), "other");
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_failed_exchange_logs_its_kind_and_never_its_message() {
    let (recorder, _guard) = LogRecorder::install();
    let (server, client) = at(SocialProvider::Github);
    server.script_token(vec![Reply::json(200, "<html>secret host.internal")]);

    assert!(client.exchange_code("c", "v").await.is_err());

    let lines = recorder.lines();
    let line = lines
        .iter()
        .find(|line| line.message == "the code exchange failed")
        .unwrap();
    assert_eq!(line.field("kind"), Some("parse"));
    assert_eq!(line.field("provider"), Some("github"));
    assert!(!format!("{lines:?}").contains("host.internal"));
}

#[test]
fn the_error_messages_say_what_is_wrong() {
    assert_eq!(
        InvalidProviderSettings::GraphVersion.to_string(),
        "the Facebook Graph API version must look like v19.0"
    );
    assert_eq!(
        InvalidProviderSettings::Url(SocialProvider::Github).to_string(),
        "the github endpoint or redirect URI is not a valid URL"
    );
}
