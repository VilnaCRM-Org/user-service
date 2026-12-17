//! The catalogues of the service, embedded in the binary, and the translator over them.

use std::collections::BTreeMap;

use shared_domain::{Arg, Domain, Locale, Translator};

use super::message::{Message, MessageSyntaxError};

const RESOURCES: [(Locale, Domain, &str); 4] = [
    (
        Locale::En,
        Domain::Messages,
        include_str!("resources/en/messages.json"),
    ),
    (
        Locale::En,
        Domain::Validators,
        include_str!("resources/en/validators.json"),
    ),
    (
        Locale::Uk,
        Domain::Messages,
        include_str!("resources/uk/messages.json"),
    ),
    (
        Locale::Uk,
        Domain::Validators,
        include_str!("resources/uk/validators.json"),
    ),
];

/// A catalogue could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum CatalogueLoadError {
    /// The resource is not a JSON object of texts.
    #[error("the {domain:?} catalogue of {locale:?} is not a JSON object of texts")]
    Json {
        /// Language of the catalogue.
        locale: Locale,
        /// Domain of the catalogue.
        domain: Domain,
        /// The parse failure.
        #[source]
        source: serde_json::Error,
    },
    /// A text does not follow the message syntax.
    #[error("the text of `{key}` in the {domain:?} catalogue of {locale:?} is invalid")]
    Message {
        /// Language of the catalogue.
        locale: Locale,
        /// Domain of the catalogue.
        domain: Domain,
        /// Key of the text.
        key: String,
        /// The syntax failure.
        #[source]
        source: MessageSyntaxError,
    },
}

type Table = BTreeMap<String, Message>;

/// The translator over the embedded JSON catalogues (`messages` and `validators`, `en` and `uk`).
#[derive(Debug, Clone)]
pub struct CatalogueTranslator {
    tables: BTreeMap<(Locale, Domain), Table>,
}

impl CatalogueTranslator {
    /// Parses the embedded catalogues.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogueLoadError`] when a resource is malformed; the resources are fixed at
    /// build time, so this fails in the first test run and never in a released binary.
    pub fn embedded() -> Result<Self, CatalogueLoadError> {
        Self::from_resources(&RESOURCES)
    }

    fn from_resources(resources: &[(Locale, Domain, &str)]) -> Result<Self, CatalogueLoadError> {
        let tables = resources
            .iter()
            .map(|&(locale, domain, json)| Ok(((locale, domain), load(locale, domain, json)?)))
            .collect::<Result<_, CatalogueLoadError>>()?;
        Ok(Self { tables })
    }

    /// The keys of one catalogue, sorted.
    #[must_use]
    pub fn keys(&self, locale: Locale, domain: Domain) -> Vec<&str> {
        self.tables
            .get(&(locale, domain))
            .map_or_default(|table| table.keys().map(String::as_str).collect())
    }

    fn message(&self, locale: Locale, domain: Domain, key: &str) -> Option<&Message> {
        self.tables.get(&(locale, domain))?.get(key)
    }

    fn lookup(&self, locale: Locale, domain: Domain, key: &str) -> Option<(Locale, &Message)> {
        [locale, Locale::default()]
            .into_iter()
            .find_map(|candidate| Some((candidate, self.message(candidate, domain, key)?)))
    }

    fn render(&self, locale: Locale, domain: Domain, key: &str, args: &[(&str, Arg)]) -> String {
        self.lookup(locale, domain, key).map_or_else(
            || key.to_owned(),
            |(found, message)| message.format(found, args),
        )
    }
}

fn load(locale: Locale, domain: Domain, json: &str) -> Result<Table, CatalogueLoadError> {
    let texts: BTreeMap<String, String> =
        serde_json::from_str(json).map_err(|source| CatalogueLoadError::Json {
            locale,
            domain,
            source,
        })?;
    texts
        .into_iter()
        .map(|(key, text)| {
            let message = Message::parse(&text).map_err(|source| CatalogueLoadError::Message {
                locale,
                domain,
                key: key.clone(),
                source,
            })?;
            Ok((key, message))
        })
        .collect()
}

impl Translator for CatalogueTranslator {
    fn translate(&self, locale: Locale, domain: Domain, key: &str, args: &[(&str, Arg)]) -> String {
        self.render(locale, domain, key, args)
    }
}

#[cfg(test)]
mod tests;
