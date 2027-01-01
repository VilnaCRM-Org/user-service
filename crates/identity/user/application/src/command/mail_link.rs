//! The link of a mail, in the language of the mail.
//!
//! The language travels in the query parameter `lang` (`en` or `uk`), so that the frontend can open
//! the page in the language of the request that caused the mail. This service never reads the
//! parameter: a link of an earlier release, which has none, works as before.

use shared_domain::Locale;

/// A page of the frontend with the token that it sends back, and the language that the mail and the
/// page share. A mail takes its own language from its link, so the two cannot differ.
#[derive(Clone, PartialEq, Eq)]
pub struct MailLink {
    url: String,
    locale: Locale,
}

impl MailLink {
    /// The link to `path` on `frontend_base_url` that carries `token` and `locale`.
    #[must_use]
    pub fn new(frontend_base_url: &str, path: &str, token: &str, locale: Locale) -> Self {
        Self {
            url: format!(
                "{}{path}?token={token}&lang={}",
                frontend_base_url.trim_end_matches('/'),
                locale.code()
            ),
            locale,
        }
    }

    /// The language of the link, and so of its mail.
    #[must_use]
    pub const fn locale(&self) -> Locale {
        self.locale
    }

    /// The address of the page, with the token in the clear.
    #[must_use]
    pub fn into_url(self) -> String {
        self.url
    }
}

impl std::fmt::Debug for MailLink {
    /// Leaves the address out of the log lines, because it holds the token.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MailLink")
            .field("locale", &self.locale)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
