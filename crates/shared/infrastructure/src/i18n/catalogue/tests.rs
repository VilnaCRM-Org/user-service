use shared_domain::{Arg, Domain, Locale, Translator as _};

use super::{CatalogueLoadError, CatalogueTranslator, RESOURCES};

const KEY_LIST: &str = include_str!("../keys.txt");

fn translator() -> CatalogueTranslator {
    CatalogueTranslator::embedded().unwrap()
}

fn catalogue_name(locale: Locale, domain: Domain) -> String {
    let domain = match domain {
        Domain::Messages => "messages",
        Domain::Validators => "validators",
    };
    format!("{}/{domain}", locale.code())
}

#[test]
fn the_catalogues_hold_exactly_the_committed_key_list() {
    let translator = translator();
    let mut actual: Vec<String> = RESOURCES
        .iter()
        .flat_map(|&(locale, domain, _json)| {
            let name = catalogue_name(locale, domain);
            translator
                .keys(locale, domain)
                .into_iter()
                .map(move |key| format!("{name} {key}"))
        })
        .collect();
    actual.sort();

    let committed: Vec<&str> = KEY_LIST.lines().collect();

    assert_eq!(actual, committed);
}

#[test]
fn both_languages_have_the_same_keys_in_each_domain() {
    let translator = translator();

    for domain in [Domain::Messages, Domain::Validators] {
        assert_eq!(
            translator.keys(Locale::En, domain),
            translator.keys(Locale::Uk, domain)
        );
    }
}

#[test]
fn translates_the_php_texts() {
    let translator = translator();
    let text = |locale, domain, key: &str| translator.translate(locale, domain, key, &[]);

    assert_eq!(
        text(Locale::En, Domain::Messages, "error.not.found.http"),
        "Not Found"
    );
    assert_eq!(
        text(Locale::Uk, Domain::Messages, "error.not.found.http"),
        "Не знайдено"
    );
    assert_eq!(
        text(Locale::Uk, Domain::Validators, "email.invalid"),
        "Це значення не є дійсною електронною адресою."
    );
    assert_eq!(
        text(Locale::Uk, Domain::Validators, "initials.spaces"),
        "Ім'я та прізвище не можуть складатися лише з пробілів"
    );
}

#[test]
fn keeps_the_folded_text_of_the_password_change_mail() {
    let translator = translator();
    let text =
        |locale| translator.translate(locale, Domain::Messages, "email.password.changed.text", &[]);

    assert_eq!(
        text(Locale::En),
        "Your account password has been updated. If you made this change, no action is needed. If not, or if you have concerns, contact our support team "
    );
    assert!(text(Locale::Uk).ends_with("зверніться до нашої служби підтримки."));
}

#[test]
fn fills_the_arguments_of_a_message() {
    let translator = translator();

    let graphql = translator.translate(
        Locale::Uk,
        Domain::Messages,
        "error.not.found.graphql",
        &[("id", Arg::from("/api/users/1"))],
    );
    let avatar = translator.translate(
        Locale::En,
        Domain::Messages,
        "error.invalid-avatar",
        &[("reason", Arg::from("too big"))],
    );

    assert_eq!(graphql, "Елемент /api/users/1 не знайдено.");
    assert_eq!(avatar, "Invalid avatar: too big");
}

#[test]
fn formats_the_batch_limit_with_the_icu_plural() {
    let translator = translator();
    let format = |locale, max: i64| {
        translator.translate(
            locale,
            Domain::Validators,
            "batch.too_large",
            &[("max", Arg::from(max))],
        )
    };

    assert_eq!(
        format(Locale::En, 100),
        "Batch must not contain more than 100 users"
    );
    assert_eq!(
        format(Locale::En, 1),
        "Batch must not contain more than 1 user"
    );
    assert_eq!(
        format(Locale::Uk, 100),
        "Група не повинна містити більше ніж 100 користувачів"
    );
    assert_eq!(
        format(Locale::Uk, 21),
        "Група не повинна містити більше ніж 21 користувача"
    );
}

#[test]
fn the_initials_length_text_keeps_both_forms_as_the_php_catalogue_does() {
    let text = translator().translate(
        Locale::En,
        Domain::Validators,
        "initials.invalid.length",
        &[("limit", Arg::from(255_u32))],
    );

    assert!(text.contains("255 characters or less"), "{text}");
}

#[test]
fn the_default_length_message_names_the_limit_in_both_languages() {
    let in_language = |locale| {
        translator().translate(
            locale,
            Domain::Validators,
            "length.max",
            &[("limit", Arg::Number(255))],
        )
    };

    assert_eq!(
        in_language(Locale::En),
        "This value is too long. It should have 255 characters or less."
    );
    assert_eq!(
        in_language(Locale::Uk),
        "Значення занадто довге. Повинно бути рівне 255 символам або менше."
    );
}

#[rstest::rstest]
#[case(1, "символу")]
#[case(21, "символу")]
#[case(2, "символам")]
#[case(254, "символам")]
#[case(11, "символам")]
fn the_length_message_follows_the_ukrainian_plural_rules_of_symfony(
    #[case] limit: i64,
    #[case] word: &str,
) {
    let text = translator().translate(
        Locale::Uk,
        Domain::Validators,
        "length.max",
        &[("limit", Arg::Number(limit))],
    );

    assert_eq!(
        text,
        format!("Значення занадто довге. Повинно бути рівне {limit} {word} або менше.")
    );
}

#[test]
fn the_collection_messages_are_the_ones_of_symfony_in_both_languages() {
    let text = |locale, key| translator().translate(locale, Domain::Validators, key, &[]);

    assert_eq!(text(Locale::En, "field.missing"), "This field is missing.");
    assert_eq!(
        text(Locale::En, "field.unexpected"),
        "This field was not expected."
    );
    assert_eq!(text(Locale::Uk, "field.missing"), "Це поле не вистачає.");
    assert_eq!(
        text(Locale::Uk, "field.unexpected"),
        "Це поле не очікується."
    );
}

#[test]
fn the_count_message_is_the_one_of_symfony_in_both_languages() {
    let text = |locale| {
        translator().translate(
            locale,
            Domain::Validators,
            "count.min",
            &[("limit", Arg::Number(1))],
        )
    };

    assert_eq!(
        text(Locale::En),
        "This collection should contain 1 element or more."
    );
    assert_eq!(
        text(Locale::Uk),
        "Ця колекція повинна містити 1 елемент чи більше."
    );
}

#[test]
fn the_english_length_message_is_singular_for_one() {
    let text = translator().translate(
        Locale::En,
        Domain::Validators,
        "length.max",
        &[("limit", Arg::Number(1))],
    );

    assert_eq!(
        text,
        "This value is too long. It should have 1 character or less."
    );
}

#[test]
fn the_default_length_message_names_another_limit_when_given_one() {
    let in_language = |locale| {
        translator().translate(
            locale,
            Domain::Validators,
            "length.max",
            &[("limit", Arg::Number(254))],
        )
    };

    assert_eq!(
        in_language(Locale::En),
        "This value is too long. It should have 254 characters or less."
    );
    assert!(in_language(Locale::Uk).contains("254"));
}

#[test]
fn an_unknown_key_comes_back_unchanged() {
    let text = translator().translate(Locale::Uk, Domain::Messages, "no.such.key", &[]);

    assert_eq!(text, "no.such.key");
}

#[test]
fn a_key_the_language_lacks_falls_back_to_english() {
    let english = r#"{"only.english": "Hello"}"#;
    let resources = [
        (Locale::En, Domain::Messages, english),
        (Locale::Uk, Domain::Messages, "{}"),
    ];
    let translator = CatalogueTranslator::from_resources(&resources).unwrap();

    assert_eq!(
        translator.translate(Locale::Uk, Domain::Messages, "only.english", &[]),
        "Hello"
    );
    assert_eq!(
        translator.keys(Locale::Uk, Domain::Validators),
        Vec::<&str>::new()
    );
}

#[test]
fn refuses_a_resource_that_is_not_a_json_object_of_texts() {
    let resources = [(Locale::En, Domain::Messages, "[1]")];

    let error = CatalogueTranslator::from_resources(&resources).unwrap_err();

    assert!(matches!(
        error,
        CatalogueLoadError::Json {
            locale: Locale::En,
            ..
        }
    ));
    assert!(error.to_string().contains("not a JSON object"));
}

#[test]
fn refuses_a_text_with_a_syntax_error() {
    let resources = [(Locale::Uk, Domain::Validators, r#"{"bad": "a {b"}"#)];

    let error = CatalogueTranslator::from_resources(&resources).unwrap_err();

    assert!(matches!(&error, CatalogueLoadError::Message { key, .. } if key == "bad"));
    assert!(error.to_string().contains("`bad`"));
}
