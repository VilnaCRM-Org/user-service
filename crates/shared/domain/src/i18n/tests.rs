use rstest::rstest;

use super::{Arg, Locale};

#[rstest]
#[case::plain("uk", Some(Locale::Uk))]
#[case::region("uk-UA", Some(Locale::Uk))]
#[case::underscore_and_case("UK_ua", Some(Locale::Uk))]
#[case::english("en-GB", Some(Locale::En))]
#[case::padded(" en ", Some(Locale::En))]
#[case::unsupported("de", None)]
#[case::empty("", None)]
fn reads_a_language_tag(#[case] tag: &str, #[case] expected: Option<Locale>) {
    assert_eq!(Locale::from_tag(tag), expected);
}

#[test]
fn names_every_locale_by_its_tag_and_defaults_to_english() {
    assert_eq!(Locale::default(), Locale::En);
    let codes: Vec<_> = Locale::ALL.iter().map(|locale| locale.code()).collect();
    assert_eq!(codes, ["en", "uk"]);
}

#[test]
fn converts_values_to_arguments() {
    assert_eq!(Arg::from("a"), Arg::Text("a".to_owned()));
    assert_eq!(Arg::from("b".to_owned()), Arg::Text("b".to_owned()));
    assert_eq!(Arg::from(7_i64), Arg::Number(7));
    assert_eq!(Arg::from(100_u32), Arg::Number(100));
}
