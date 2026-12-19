//! The endpoints of the providers and the authorization URL.
//!
//! The authorization URL is built the way the PHP client builds it: the parameters in the same
//! order, the scopes joined with the separator of the provider, and every value encoded by RFC 3986
//! (a space is `%20`).

use user_domain::social::SocialProvider;

/// The endpoints of one provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderUrls {
    /// Where the browser is sent.
    pub authorization: String,
    /// Where the code is exchanged.
    pub token: String,
    /// Where the account is read.
    pub userinfo: String,
    /// GitHub only: where the addresses of the account are read.
    pub emails: Option<String>,
}

impl ProviderUrls {
    /// The endpoints of the provider on the internet; `graph_version` is the Facebook Graph API
    /// version (`v19.0`).
    #[must_use]
    pub fn production(provider: SocialProvider, graph_version: &str) -> Self {
        match provider {
            SocialProvider::Github => Self {
                authorization: "https://github.com/login/oauth/authorize".to_owned(),
                token: "https://github.com/login/oauth/access_token".to_owned(),
                userinfo: "https://api.github.com/user".to_owned(),
                emails: Some("https://api.github.com/user/emails".to_owned()),
            },
            SocialProvider::Google => Self {
                authorization: "https://accounts.google.com/o/oauth2/v2/auth".to_owned(),
                token: "https://oauth2.googleapis.com/token".to_owned(),
                userinfo: "https://openidconnect.googleapis.com/v1/userinfo".to_owned(),
                emails: None,
            },
            SocialProvider::Facebook => Self {
                authorization: format!("https://www.facebook.com/{graph_version}/dialog/oauth"),
                token: format!("https://graph.facebook.com/{graph_version}/oauth/access_token"),
                userinfo: format!("https://graph.facebook.com/{graph_version}/me"),
                emails: None,
            },
            SocialProvider::Twitter => Self {
                authorization: "https://twitter.com/i/oauth2/authorize".to_owned(),
                token: "https://api.twitter.com/2/oauth2/token".to_owned(),
                userinfo: "https://api.twitter.com/2/users/me?user.fields=id,name,username,profile_image_url,confirmed_email".to_owned(),
                emails: None,
            },
        }
    }

    /// Endpoints of a stand-in provider served at `base`: `/{provider}/authorize`, `/token`,
    /// `/userinfo` and, for GitHub, `/emails`. The load-test stack and the Schemathesis run use it
    /// through `OAUTH_PROVIDER_BASE_URL`; production refuses that setting.
    #[must_use]
    pub fn sandbox(provider: SocialProvider, base: &str) -> Self {
        Self::under(
            provider,
            &format!("{}/{}", base.trim_end_matches('/'), provider.as_str()),
        )
    }

    /// Endpoints under `base` (`/authorize`, `/token`, `/userinfo`, `/emails`): a provider that a
    /// test serves on a local port.
    #[must_use]
    pub fn under(provider: SocialProvider, base: &str) -> Self {
        let base = base.trim_end_matches('/');
        Self {
            authorization: format!("{base}/authorize"),
            token: format!("{base}/token"),
            userinfo: format!("{base}/userinfo"),
            emails: matches!(provider, SocialProvider::Github).then(|| format!("{base}/emails")),
        }
    }
}

/// The scopes the PHP client asks for.
pub(super) const fn scopes(provider: SocialProvider) -> &'static [&'static str] {
    match provider {
        SocialProvider::Github => &["user:email"],
        SocialProvider::Google => &["openid", "email", "profile"],
        SocialProvider::Facebook => &["email"],
        SocialProvider::Twitter => &["tweet.read", "users.email", "users.read"],
    }
}

/// The separator the PHP client joins the scopes with: Google and Twitter use a space, the others
/// the default comma.
pub(super) const fn scope_separator(provider: SocialProvider) -> &'static str {
    match provider {
        SocialProvider::Google | SocialProvider::Twitter => " ",
        SocialProvider::Github | SocialProvider::Facebook => ",",
    }
}

/// What identifies the application to the provider in the authorization URL.
#[derive(Debug, Clone, Copy)]
pub(super) struct Application<'a> {
    pub(super) client_id: &'a str,
    pub(super) redirect_uri: &'a str,
}

/// The authorization URL of `provider` for `state` and the S256 `code_challenge`.
///
/// The parameters come in the order of the PHP client: `state`, `scope`, `code_challenge`,
/// `code_challenge_method`, `response_type`, `approval_prompt` (not for Google, which does not
/// support it), `redirect_uri`, `client_id`.
pub(super) fn authorization_url(
    provider: SocialProvider,
    base: &str,
    application: Application<'_>,
    state: &str,
    code_challenge: &str,
) -> String {
    let scope = scopes(provider).join(scope_separator(provider));
    let mut pairs = vec![
        ("state", state),
        ("scope", scope.as_str()),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("response_type", "code"),
    ];
    if !matches!(provider, SocialProvider::Google) {
        pairs.push(("approval_prompt", "auto"));
    }
    pairs.push(("redirect_uri", application.redirect_uri));
    pairs.push(("client_id", application.client_id));
    let query = pairs
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let glue = if base.contains('?') { '&' } else { '?' };
    format!("{base}{glue}{query}")
}

/// RFC 3986 percent-encoding: letters, digits and `-._~` stay, every other byte is `%XX`.
pub(super) fn encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.extend(
                [byte >> 4, byte & 0x0f]
                    .into_iter()
                    .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
                    .map(|digit| digit.to_ascii_uppercase()),
            );
        }
    }
    encoded
}

#[cfg(test)]
mod tests;
