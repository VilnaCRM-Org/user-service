use rstest::rstest;

use super::report_revert;

#[rstest]
#[case(Some(20_260_101_000_000), "reverted 20260101000000\n")]
#[case(None, "nothing to revert\n")]
fn the_revert_report_names_the_version_or_says_there_is_nothing(
    #[case] version: Option<i64>,
    #[case] expected: &str,
) {
    let mut stdout = Vec::new();

    report_revert(version, &mut stdout).unwrap();

    assert_eq!(String::from_utf8(stdout).unwrap(), expected);
}
