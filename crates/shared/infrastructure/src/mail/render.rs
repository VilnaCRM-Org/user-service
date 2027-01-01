//! The mail renderer: translates the subject and the text of an intent and fills one of the three
//! templates of the PHP service.
//!
//! The templates are the Twig files of the PHP service with the Inky markup written out as the
//! tables Inky produces; the texts come from the `messages` catalogue, so they are the PHP texts,
//! "Welcome1" typo included. Two things are not of PHP, because its mails were always in English: the
//! greeting of a notice is a text of the catalogue, and the HTML names its language (`lang`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use minijinja::value::ValueKind;
use minijinja::{AutoEscape, Environment, Error, Output, State, Value, escape_formatter};
use shared_domain::i18n::{Arg, Domain, Translator};
use shared_domain::port::mail::{
    MailIntent, MailRenderer, MailTemplate, RenderError, RenderedMail,
};

/// The catalogue keys that a template shows, by the name it reads them under (`t.<name>`).
const CONFIRMATION_TEXTS: [&str; 5] = ["title", "message", "button", "link_info", "expires_info"];
const RESET_TEXTS: [&str; 5] = ["title", "message", "button", "token_info", "expires_info"];
const NOTICE_TEXTS: [&str; 1] = ["greeting"];

/// Renders intents with the embedded templates.
#[derive(Debug)]
pub struct TemplateRenderer {
    translator: Arc<dyn Translator>,
    environment: Environment<'static>,
}

impl TemplateRenderer {
    /// A renderer that takes its texts from `translator`.
    ///
    /// # Errors
    ///
    /// [`RenderError`] when an embedded template does not compile.
    pub fn new(translator: Arc<dyn Translator>) -> Result<Self, RenderError> {
        Self::with_templates(translator, &TEMPLATES)
    }

    /// A renderer over `templates`, as `(name, source)`.
    fn with_templates(
        translator: Arc<dyn Translator>,
        templates: &[(&'static str, &'static str)],
    ) -> Result<Self, RenderError> {
        let mut environment = Environment::new();
        environment.set_auto_escape_callback(|name| {
            if Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("html"))
            {
                AutoEscape::Html
            } else {
                AutoEscape::None
            }
        });
        environment.set_formatter(twig_formatter);
        for (name, source) in templates.iter().copied() {
            environment
                .add_template(name, source)
                .map_err(|error| failed(&error))?;
        }
        Ok(Self {
            translator,
            environment,
        })
    }

    fn text(&self, intent: &MailIntent, key: &str) -> String {
        let args = intent
            .variables
            .iter()
            .map(|(name, value)| (name.as_str(), Arg::Text(value.clone())))
            .collect::<Vec<_>>();
        self.translator
            .translate(intent.locale, Domain::Messages, key, &args)
    }

    /// The `t` map of the template: its fixed texts in the language of the mail.
    fn texts(&self, intent: &MailIntent) -> BTreeMap<&'static str, String> {
        let (prefix, names) = match intent.template {
            MailTemplate::EmailConfirmation => {
                ("email_confirmation", CONFIRMATION_TEXTS.as_slice())
            }
            MailTemplate::PasswordReset => ("password_reset", RESET_TEXTS.as_slice()),
            MailTemplate::Notice => ("notice", NOTICE_TEXTS.as_slice()),
        };
        names
            .iter()
            .map(|name| (*name, self.text(intent, &format!("{prefix}.{name}"))))
            .collect()
    }

    /// The values of a template: the variables of the intent, then the translated texts, which a
    /// variable of the same name cannot replace.
    fn context(
        intent: &MailIntent,
        subject: &str,
        content: &str,
        texts: BTreeMap<&'static str, String>,
    ) -> Value {
        let mut values: BTreeMap<String, Value> = intent
            .variables
            .iter()
            .map(|(name, value)| (name.clone(), Value::from(value.as_str())))
            .collect();
        values.insert("lang".to_owned(), Value::from(intent.locale.code()));
        values.insert("subject".to_owned(), Value::from(subject));
        values.insert("content".to_owned(), Value::from(content));
        values.insert("t".to_owned(), Value::from_pairs(texts));
        Value::from_pairs(values)
    }

    fn fill(&self, name: &str, context: &Value) -> Result<String, RenderError> {
        self.environment
            .get_template(name)
            .and_then(|template| template.render(context))
            .map_err(|error| failed(&error))
    }
}

/// Escapes like Twig: only `& < > " '` in HTML, so a URL reads as it was written; everything
/// else is minijinja's own formatting.
fn twig_formatter(
    out: &mut Output<'_>,
    state: &mut State<'_, '_>,
    value: &Value,
) -> Result<(), Error> {
    if !matches!(state.auto_escape(), AutoEscape::Html)
        || value.is_safe()
        || value.kind() != ValueKind::String
    {
        return escape_formatter(out, state, value);
    }
    for character in value.to_string().chars() {
        match character {
            '&' => out.write_str("&amp;")?,
            '<' => out.write_str("&lt;")?,
            '>' => out.write_str("&gt;")?,
            '"' => out.write_str("&quot;")?,
            '\'' => out.write_str("&#039;")?,
            other => out.write_char(other)?,
        }
    }
    Ok(())
}

/// `(name, source)` of every embedded template.
const TEMPLATES: [(&str, &str); 6] = [
    ("confirm.html", include_str!("templates/confirm.html.twig")),
    ("confirm.txt", include_str!("templates/confirm.txt")),
    (
        "email_confirmation.html",
        include_str!("templates/email_confirmation.html.twig"),
    ),
    (
        "email_confirmation.txt",
        include_str!("templates/email_confirmation.txt"),
    ),
    (
        "password_reset.html",
        include_str!("templates/password_reset.html.twig"),
    ),
    (
        "password_reset.txt",
        include_str!("templates/password_reset.txt"),
    ),
];

/// The error without the template source or the values, which may hold a token.
fn failed(error: &Error) -> RenderError {
    RenderError {
        reason: error.kind().to_string(),
    }
}

impl MailRenderer for TemplateRenderer {
    fn render(&self, intent: &MailIntent, message_id: &str) -> Result<RenderedMail, RenderError> {
        let subject = self.text(intent, &intent.subject_key);
        let content = self.text(intent, &intent.text_key);
        let values = Self::context(intent, &subject, &content, self.texts(intent));
        let name = intent.template.name();
        Ok(RenderedMail {
            message_id: message_id.to_owned(),
            to: intent.recipient.clone(),
            html: self.fill(&format!("{name}.html"), &values)?,
            text: self.fill(&format!("{name}.txt"), &values)?,
            subject,
        })
    }
}

#[cfg(test)]
mod tests;
