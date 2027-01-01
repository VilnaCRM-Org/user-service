use rstest::rstest;
use shared_domain::Locale;

use super::MailLink;

#[rstest]
#[case::english(
    "https://app.example.com",
    Locale::En,
    "https://app.example.com/page?token=abc&lang=en"
)]
#[case::ukrainian(
    "https://app.example.com",
    Locale::Uk,
    "https://app.example.com/page?token=abc&lang=uk"
)]
#[case::base_with_a_slash(
    "https://app.example.com/",
    Locale::Uk,
    "https://app.example.com/page?token=abc&lang=uk"
)]
fn the_link_is_the_page_with_the_token_first_and_the_language_after_it(
    #[case] frontend_base_url: &str,
    #[case] locale: Locale,
    #[case] url: &str,
) {
    let link = MailLink::new(frontend_base_url, "/page", "abc", locale);

    assert_eq!(link.locale(), locale);
    assert_eq!(link.into_url(), url);
}

#[test]
fn the_debug_form_leaves_the_token_out() {
    let link = MailLink::new("https://app.example.com", "/page", "s3cr3t", Locale::Uk);

    assert_eq!(format!("{link:?}"), "MailLink { locale: Uk, .. }");
}
