use std::collections::BTreeMap;
use std::sync::Arc;

use shared_domain::i18n::Locale;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailRenderer as _, MailTemplate};
use shared_domain::value_object::uuid::Uuid;

use super::TemplateRenderer;
use crate::i18n::CatalogueTranslator;

fn renderer() -> TemplateRenderer {
    TemplateRenderer::new(Arc::new(CatalogueTranslator::embedded().unwrap())).unwrap()
}

fn intent(
    template: MailTemplate,
    locale: Locale,
    subject_key: &str,
    text_key: &str,
    variables: &[(&str, &str)],
) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: Uuid::from_uuid(uuid::Uuid::from_u128(1)),
            event_type: "UserRegistered".to_owned(),
            subscriber: "confirmation".to_owned(),
            role: "primary".to_owned(),
        },
        recipient: "user@example.com".to_owned(),
        locale,
        template,
        subject_key: subject_key.to_owned(),
        text_key: text_key.to_owned(),
        variables: variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect::<BTreeMap<_, _>>(),
        token: None,
    }
}

fn confirmation(locale: Locale) -> MailIntent {
    intent(
        MailTemplate::EmailConfirmation,
        locale,
        "email.confirm.subject",
        "email.confirm.text",
        &[(
            "confirmationUrl",
            "https://app.example/confirm-email?token=t0k",
        )],
    )
}

#[test]
fn the_confirmation_mail_has_the_php_english_texts_and_the_link() {
    let mail = renderer()
        .render(&confirmation(Locale::En), "id@example.com")
        .unwrap();

    assert_eq!(mail.subject, "VilnaCRM email confirmation");
    assert_eq!(mail.to, "user@example.com");
    assert_eq!(mail.message_id, "id@example.com");
    for text in [
        "Confirm Your Email",
        "Click the button below to confirm your email address.",
        "Confirm Email",
        "If the button does not work, open this link",
        "This link will expire in 24 hours.",
    ] {
        assert!(mail.html.contains(text), "{text}");
        assert!(
            mail.text.contains(text) || text.starts_with("If the"),
            "{text}"
        );
    }
    assert!(
        mail.html
            .contains(r#"href="https://app.example/confirm-email?token=t0k""#)
    );
}

#[test]
fn the_confirmation_mail_has_the_php_ukrainian_texts() {
    let mail = renderer()
        .render(&confirmation(Locale::Uk), "id@example.com")
        .unwrap();

    assert!(mail.html.contains("Підтвердіть електронну пошту"));
    assert!(mail.html.contains("Це посилання діє протягом 24 годин."));
    assert_ne!(mail.subject, "VilnaCRM email confirmation");
}

#[test]
fn the_password_reset_mail_shows_the_token_and_the_link() {
    let reset = intent(
        MailTemplate::PasswordReset,
        Locale::En,
        "email.password_reset.subject",
        "email.password_reset.text",
        &[
            ("token", "r3s3t"),
            ("tokenValue", "r3s3t"),
            ("resetUrl", "https://app.example/password-reset?token=r3s3t"),
        ],
    );

    let mail = renderer().render(&reset, "id@example.com").unwrap();

    assert!(mail.html.contains("Password Reset Request"));
    assert!(mail.html.contains("Token: r3s3t"));
    assert!(mail.html.contains("This link will expire in 1 hour."));
    assert!(
        mail.text
            .contains("Reset Password: https://app.example/password-reset?token=r3s3t")
    );
}

#[test]
fn a_notice_keeps_the_welcome1_typo_of_the_php_template() {
    let notice = intent(
        MailTemplate::Notice,
        Locale::En,
        "email_change.completed.subject",
        "email_change.completed.text",
        &[("newEmail", "new@example.com")],
    );

    let mail = renderer().render(&notice, "id@example.com").unwrap();

    assert_eq!(mail.subject, "Email address changed");
    assert!(mail.html.contains("Welcome1 Email address changed!"));
    assert!(
        mail.html
            .contains("Your account email was changed to new@example.com.")
    );
    assert!(mail.text.starts_with("Welcome1 Email address changed!"));
}

#[test]
fn a_value_is_escaped_in_the_html_and_left_alone_in_the_text() {
    let mut hostile = confirmation(Locale::En);
    hostile.variables.insert(
        "confirmationUrl".to_owned(),
        "https://x/?a=1&b=<script>".to_owned(),
    );

    let mail = renderer().render(&hostile, "id@example.com").unwrap();

    assert!(mail.html.contains("a=1&amp;b=&lt;script&gt;"));
    assert!(!mail.html.contains("<script>"));
    assert!(mail.text.contains("https://x/?a=1&b=<script>"));
}

#[test]
fn a_template_value_that_is_missing_renders_empty_instead_of_failing() {
    let mut bare = confirmation(Locale::En);
    bare.variables.clear();

    assert!(renderer().render(&bare, "id@example.com").is_ok());
}

#[test]
fn quotes_are_escaped_in_the_html_like_twig_does() {
    let mut hostile = confirmation(Locale::En);
    hostile.variables.insert(
        "confirmationUrl".to_owned(),
        "https://x/?a=\"1\"&b='2'".to_owned(),
    );

    let mail = renderer().render(&hostile, "id@example.com").unwrap();

    assert!(mail.html.contains("a=&quot;1&quot;&amp;b=&#039;2&#039;"));
}

#[test]
fn a_template_that_does_not_exist_is_a_render_error_without_its_source() {
    let error = renderer()
        .fill("missing.html", &minijinja::Value::UNDEFINED)
        .unwrap_err();

    assert_ne!(error.reason, "");
}

#[test]
fn a_template_that_does_not_compile_is_a_render_error() {
    let translator = Arc::new(CatalogueTranslator::embedded().unwrap());

    let built = TemplateRenderer::with_templates(translator, &[("broken.html", "{% if %}")]);

    assert!(built.is_err());
}

fn shown(template: &str, value: minijinja::Value) -> String {
    let mut environment = minijinja::Environment::new();
    environment.set_formatter(super::twig_formatter);
    environment.add_template(template, "{{ value }}").unwrap();
    environment
        .get_template(template)
        .unwrap()
        .render(minijinja::context! { value })
        .unwrap()
}

#[test]
fn the_formatter_escapes_only_html_strings_that_are_not_safe_and_leaves_the_rest_to_minijinja() {
    // A string in HTML takes the Twig escapes.
    assert_eq!(
        shown("a.html", minijinja::Value::from("<a href=\"x\">'&'</a>")),
        "&lt;a href=&quot;x&quot;&gt;&#039;&amp;&#039;&lt;/a&gt;"
    );
    // A string that is marked safe is written as it is.
    assert_eq!(
        shown(
            "a.html",
            minijinja::Value::from_safe_string("<b>'x'</b>".to_owned())
        ),
        "<b>'x'</b>"
    );
    // Outside HTML nothing is escaped.
    assert_eq!(
        shown("a.txt", minijinja::Value::from("<b>'x'</b>")),
        "<b>'x'</b>"
    );
    // A value that is no string keeps the escapes of minijinja, not the ones of Twig.
    assert_eq!(
        shown("a.html", minijinja::Value::from(vec!["it's"])),
        "[&quot;it&#x27;s&quot;]"
    );
}
