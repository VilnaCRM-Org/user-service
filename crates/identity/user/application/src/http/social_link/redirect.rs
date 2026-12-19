//! The address that the browser lands on after a link flow.
//!
//! It is built as `SocialLinkRedirectUrlFactory` and `FrontendUrlFactory` build it: `FRONTEND_BASE_URL` + `OAUTH_SOCIAL_LINK_REDIRECT_PATH`, with the result
//! code and the provider in the query and never a token or a provider account id.

/// Builds the address of the frontend page that shows the result of a link flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRedirect {
    base: String,
    path: String,
}

impl LinkRedirect {
    /// The factory for `path` on the origin `frontend_base_url`; a trailing `/` of the origin is
    /// dropped. The configuration has checked both.
    #[must_use]
    pub fn new(frontend_base_url: &str, path: &str) -> Self {
        Self {
            base: frontend_base_url.trim().trim_end_matches('/').to_owned(),
            path: path.to_owned(),
        }
    }

    /// The address for `result` of the link of `provider`:
    /// `{base}{path}?social_link={result}&provider={provider}`.
    #[must_use]
    pub fn url(&self, provider: &str, result: &str) -> String {
        format!(
            "{}{}?social_link={}&provider={}",
            self.base,
            self.path,
            encode(result),
            encode(provider)
        )
    }
}

/// The form encoding of `http_build_query` (RFC 1738): letters, digits and `-._` stay, a space is
/// `+`, every other byte is `%XX`.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                let digits = [other >> 4, other & 0x0F]
                    .map(|nibble| char::from_digit(u32::from(nibble), 16));
                out.extend(
                    digits
                        .into_iter()
                        .flatten()
                        .map(|digit| digit.to_ascii_uppercase()),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
