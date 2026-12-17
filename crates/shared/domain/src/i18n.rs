//! Localisation port: the languages of the service, the catalogue domains and the translator.

/// A language the service answers in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Locale {
    /// English, the language of the fallback.
    #[default]
    En,
    /// Ukrainian.
    Uk,
}

impl Locale {
    /// Every supported language, the fallback first.
    pub const ALL: [Self; 2] = [Self::En, Self::Uk];

    /// The language tag of the locale, as it is sent in `Content-Language`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Uk => "uk",
        }
    }

    /// The locale of a language tag such as `uk`, `uk-UA` or `UK_ua`; a tag of an unsupported
    /// language gives `None`.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.split(['-', '_']).next().unwrap_or_default();
        Self::ALL
            .into_iter()
            .find(|locale| locale.code().eq_ignore_ascii_case(primary.trim()))
    }
}

/// A catalogue of texts: the Symfony translation domains of the PHP service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Domain {
    /// Error titles, mail subjects and bodies and page texts.
    Messages,
    /// Messages of constraint violations.
    Validators,
}

/// The value of a placeholder of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    /// Text, inserted as it is.
    Text(String),
    /// A number; it also selects the form of a `plural` placeholder.
    Number(i64),
}

impl From<&str> for Arg {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Arg {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<i64> for Arg {
    fn from(value: i64) -> Self {
        Self::Number(value)
    }
}

impl From<u32> for Arg {
    fn from(value: u32) -> Self {
        Self::Number(i64::from(value))
    }
}

/// Turns a message key into the text of a language.
///
/// A key that the language lacks falls back to English; a key that no catalogue has comes back
/// unchanged, so a missing text is visible and never fails a request.
pub trait Translator: std::fmt::Debug + Send + Sync {
    /// The text of `key` in `locale`, with `args` filled in.
    fn translate(&self, locale: Locale, domain: Domain, key: &str, args: &[(&str, Arg)]) -> String;
}

#[cfg(test)]
mod tests;
