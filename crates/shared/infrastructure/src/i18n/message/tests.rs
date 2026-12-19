use rstest::rstest;
use shared_domain::{Arg, Locale};

use super::{Message, category};

fn format(source: &str, locale: Locale, args: &[(&str, Arg)]) -> String {
    Message::parse(source).unwrap().format(locale, args)
}

#[test]
fn formats_plain_text() {
    assert_eq!(format("Not Found", Locale::En, &[]), "Not Found");
}

#[rstest]
#[case::tight("Item {id} not found.")]
#[case::spaced("Item { id } not found.")]
fn fills_a_placeholder(#[case] source: &str) {
    let text = format(source, Locale::En, &[("id", Arg::from("/api/users/1"))]);

    assert_eq!(text, "Item /api/users/1 not found.");
}

#[test]
fn keeps_a_placeholder_without_an_argument() {
    assert_eq!(format("a {x} b", Locale::En, &[]), "a {x} b");
}

#[test]
fn formats_a_number_argument_with_grouping() {
    let args = [("n", Arg::Number(1_234_567))];

    assert_eq!(format("{n}", Locale::En, &args), "1,234,567");
    assert_eq!(format("{n}", Locale::Uk, &args), "1\u{a0}234\u{a0}567");
    assert_eq!(format("{n}", Locale::En, &[("n", Arg::Number(-12))]), "-12");
    assert_eq!(format("{n}", Locale::En, &[("n", Arg::Number(999))]), "999");
}

const BATCH_EN: &str =
    "Batch must not contain more than {max, plural, one {# user} other {# users}}";
const BATCH_UK: &str = "Група не повинна містити більше ніж {max, plural, one {# користувача} few {# користувачів} many {# користувачів} other {# користувача}}";

#[rstest]
#[case::one(1, "Batch must not contain more than 1 user")]
#[case::many(100, "Batch must not contain more than 100 users")]
#[case::zero(0, "Batch must not contain more than 0 users")]
#[case::grouped(1000, "Batch must not contain more than 1,000 users")]
fn picks_the_english_plural_form(#[case] max: i64, #[case] expected: &str) {
    assert_eq!(
        format(BATCH_EN, Locale::En, &[("max", Arg::Number(max))]),
        expected
    );
}

#[rstest]
#[case::one(1, "1 користувача")]
#[case::twenty_one(21, "21 користувача")]
#[case::eleven_is_many(11, "11 користувачів")]
#[case::few(2, "2 користувачів")]
#[case::few_end(24, "24 користувачів")]
#[case::twelve_is_many(12, "12 користувачів")]
#[case::many(5, "5 користувачів")]
#[case::hundred(100, "100 користувачів")]
#[case::zero(0, "0 користувачів")]
#[case::negative(-5, "-5 користувачів")]
fn picks_the_ukrainian_plural_form(#[case] max: i64, #[case] expected: &str) {
    let text = format(BATCH_UK, Locale::Uk, &[("max", Arg::Number(max))]);

    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn reads_a_numeric_text_argument_and_exact_selectors() {
    let source = "{n, plural, =0 {none} one {one} other {#}}";

    assert_eq!(format(source, Locale::En, &[("n", Arg::from("0"))]), "none");
    assert_eq!(
        format(source, Locale::En, &[("n", Arg::from(" 1 "))]),
        "one"
    );
    assert_eq!(format(source, Locale::En, &[("n", Arg::Number(3))]), "3");
}

#[test]
fn writes_nothing_for_a_plural_without_a_number_or_a_matching_case() {
    let source = "[{n, plural, one {x}}]";

    assert_eq!(format(source, Locale::En, &[]), "[]");
    assert_eq!(
        format(source, Locale::En, &[("n", Arg::from("many"))]),
        "[]"
    );
    assert_eq!(format(source, Locale::En, &[("n", Arg::Number(2))]), "[]");
}

#[test]
fn expands_placeholders_inside_a_plural_case() {
    let source = "{n, plural, other {{who} has # items}}";
    let args = [("n", Arg::Number(4)), ("who", Arg::from("Ann"))];

    assert_eq!(format(source, Locale::En, &args), "Ann has 4 items");
}

#[rstest]
#[case::apostrophe_in_a_word("Ім'я та прізвище", "Ім'я та прізвище")]
#[case::doubled("it''s", "it's")]
#[case::quoted_brace("a '{b}' c", "a {b} c")]
#[case::quoted_with_doubled_apostrophe("'{it''s}'", "{it's}")]
#[case::trailing_apostrophe("end'", "end'")]
#[case::hash_outside_a_plural("# not a number", "# not a number")]
#[case::unterminated_quote("'{open", "{open")]
fn handles_apostrophes_and_hashes(#[case] source: &str, #[case] expected: &str) {
    assert_eq!(format(source, Locale::En, &[]), expected);
}

#[rstest]
#[case::unclosed("a {b", "unclosed brace")]
#[case::unclosed_after_name("a {b,", "unclosed brace")]
#[case::unmatched_close("a } b", "unmatched closing brace")]
#[case::not_plural("{n, select, a {x}}", "only plural selections are supported")]
#[case::no_cases("{n, plural, }", "a selection needs at least one case")]
#[case::unclosed_case("{n, plural, one {x", "unclosed brace")]
#[case::unclosed_selector("{n, plural, one", "unclosed brace")]
fn rejects_a_malformed_message(#[case] source: &str, #[case] reason: &str) {
    let error = Message::parse(source).unwrap_err();

    assert_eq!(error.reason, reason);
    assert_eq!(error.source_text, source);
    assert!(error.to_string().contains(reason));
}

#[rstest]
#[case(1, "one")]
#[case(21, "one")]
#[case(101, "one")]
#[case(11, "many")]
#[case(111, "many")]
#[case(2, "few")]
#[case(3, "few")]
#[case(4, "few")]
#[case(22, "few")]
#[case(104, "few")]
#[case(12, "many")]
#[case(13, "many")]
#[case(14, "many")]
#[case(112, "many")]
#[case(0, "many")]
#[case(5, "many")]
#[case(100, "many")]
#[case(-2, "few")]
fn the_ukrainian_plural_categories_follow_cldr(#[case] value: i64, #[case] expected: &str) {
    assert_eq!(category(Locale::Uk, value), expected);
}

#[rstest]
#[case(1, "one")]
#[case(-1, "one")]
#[case(0, "other")]
#[case(2, "other")]
fn the_english_plural_categories_follow_cldr(#[case] value: i64, #[case] expected: &str) {
    assert_eq!(category(Locale::En, value), expected);
}
