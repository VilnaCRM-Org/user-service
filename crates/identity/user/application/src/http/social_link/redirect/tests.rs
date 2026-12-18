use super::LinkRedirect;

#[test]
fn the_address_has_the_result_and_the_provider_in_the_query() {
    let redirect = LinkRedirect::new("https://app.test/", "/settings/social");

    assert_eq!(
        redirect.url("github", "linked"),
        "https://app.test/settings/social?social_link=linked&provider=github"
    );
}

#[test]
fn the_values_are_form_encoded() {
    let redirect = LinkRedirect::new(" https://app.test ", "/p");

    assert_eq!(
        redirect.url("a b&c", "x-y._~é"),
        "https://app.test/p?social_link=x-y._%7E%C3%A9&provider=a+b%26c"
    );
}
