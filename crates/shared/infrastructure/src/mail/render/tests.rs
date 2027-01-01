use std::collections::BTreeMap;
use std::sync::Arc;

use rstest::rstest;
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

const LINK: &str = "https://app.example/page?token=t0k&lang=uk";
const LINKED: [(&str, &str); 5] = [
    ("confirmationUrl", LINK),
    ("resetUrl", LINK),
    ("confirmUrl", LINK),
    ("cancelUrl", LINK),
    ("tokenValue", "t0k"),
];

#[rstest]
#[case::confirmation(MailTemplate::EmailConfirmation, "email.confirm")]
#[case::password_reset(MailTemplate::PasswordReset, "email.password_reset")]
#[case::password_reset_notice(MailTemplate::Notice, "email.password.reset.confirmed")]
#[case::email_change_confirmation(MailTemplate::Notice, "email_change.confirm")]
#[case::email_change_notice(MailTemplate::Notice, "email_change.requested")]
#[case::email_change_completed(MailTemplate::Notice, "email_change.completed")]
fn a_mail_in_ukrainian_has_no_word_of_another_language(
    #[case] template: MailTemplate,
    #[case] texts: &str,
) {
    let mut intent = intent(
        template,
        Locale::Uk,
        &format!("{texts}.subject"),
        &format!("{texts}.text"),
        &LINKED,
    );
    for address in ["oldEmail", "newEmail"] {
        intent
            .variables
            .insert(address.to_owned(), "someone@example.com".to_owned());
    }

    let mail = renderer().render(&intent, "id@example.com").unwrap();

    assert!(mail.html.contains(r#"lang="uk""#));
    for part in [&mail.subject, &mail.text, &without_tags(&mail.html)] {
        assert_eq!(latin_words(part), "", "{part}");
        assert_ne!(part.trim(), "");
    }
}

/// The text between the tags of `html`.
fn without_tags(html: &str) -> String {
    html.split('<')
        .filter_map(|piece| piece.split_once('>').map(|(_tag, text)| text))
        .collect()
}

/// What of `text` is written in Latin letters, without the values of the mail and the brand.
fn latin_words(text: &str) -> String {
    let link = LINK.replace('&', "&amp;");
    [&link, LINK, "someone@example.com", "t0k", "VilnaCRM"]
        .iter()
        .fold(text.to_owned(), |left, value| left.replace(value, ""))
        .chars()
        .filter(char::is_ascii_alphabetic)
        .collect()
}

#[test]
fn a_link_with_a_language_is_whole_in_both_parts_of_a_mail() {
    let mut linked = confirmation(Locale::Uk);
    linked
        .variables
        .insert("confirmationUrl".to_owned(), LINK.to_owned());

    let mail = renderer().render(&linked, "id@example.com").unwrap();

    assert!(mail.text.contains(LINK));
    assert!(
        mail.html
            .contains(r#"href="https://app.example/page?token=t0k&amp;lang=uk""#)
    );
}

#[test]
fn the_html_names_the_language_of_the_mail() {
    let mail = renderer()
        .render(&confirmation(Locale::En), "id@example.com")
        .unwrap();

    assert!(mail.html.contains(r#"lang="en""#));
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
