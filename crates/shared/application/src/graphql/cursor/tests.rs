use rstest::rstest;

use super::{PageArgs, Window, decode, encode, window};

#[rstest]
#[case(0, "MA==")]
#[case(1, "MQ==")]
#[case(9, "OQ==")]
#[case(10, "MTA=")]
#[case(99, "OTk=")]
#[case(100, "MTAw")]
#[case(1234, "MTIzNA==")]
fn a_cursor_is_the_base64_of_the_decimal_offset(#[case] offset: u64, #[case] cursor: &str) {
    assert_eq!(encode(offset), cursor);
    assert_eq!(decode(cursor), Some(offset));
}

#[rstest]
#[case("")]
#[case("====")]
#[case("!!!!")]
#[case("YWJj")]
#[case("LTE=")]
#[case("KzU=")]
fn a_value_that_is_not_the_cursor_of_an_offset_is_refused(#[case] cursor: &str) {
    assert_eq!(decode(cursor), None);
}

#[test]
fn a_cursor_without_padding_is_still_decoded() {
    assert_eq!(decode("MTA"), Some(10));
}

fn args(
    first: Option<i32>,
    last: Option<i32>,
    after: Option<u64>,
    before: Option<u64>,
) -> PageArgs {
    PageArgs {
        first,
        last,
        after: after.map(encode),
        before: before.map(encode),
    }
}

#[rstest]
#[case::default_page_size(args(None, None, None, None), 100, 0, 30)]
#[case::default_is_bounded_by_total(args(None, None, None, None), 5, 0, 5)]
#[case::first(args(Some(10), None, None, None), 100, 0, 10)]
#[case::first_is_capped(args(Some(500), None, None, None), 1000, 0, 100)]
#[case::first_is_bounded_by_total(args(Some(10), None, None, None), 3, 0, 3)]
#[case::after(args(Some(10), None, Some(9), None), 100, 10, 20)]
#[case::after_the_end(args(Some(10), None, Some(200), None), 100, 100, 100)]
#[case::last(args(None, Some(10), None, None), 100, 90, 100)]
#[case::last_before(args(None, Some(10), None, Some(50)), 100, 40, 50)]
#[case::last_is_bounded_by_start(args(None, Some(10), Some(94), None), 100, 95, 100)]
#[case::before(args(None, None, None, Some(7)), 100, 0, 7)]
#[case::before_beyond_total(args(None, None, None, Some(700)), 100, 0, 30)]
#[case::first_and_last(args(Some(20), Some(5), None, None), 100, 15, 20)]
#[case::empty_collection(args(Some(10), None, None, None), 0, 0, 0)]
fn the_window_follows_the_arguments(
    #[case] args: PageArgs,
    #[case] total: u64,
    #[case] start: u64,
    #[case] end: u64,
) {
    let window = window(&args, total).unwrap();

    assert_eq!(window, Window { start, end });
    assert_eq!(window.len(), end.saturating_sub(start));
    assert_eq!(window.is_empty(), start == end);
}

#[rstest]
#[case::bad_after(PageArgs { after: Some("!".to_owned()), ..PageArgs::default() })]
#[case::bad_before(PageArgs { before: Some("!".to_owned()), ..PageArgs::default() })]
#[case::negative_first(PageArgs { first: Some(-1), ..PageArgs::default() })]
#[case::negative_last(PageArgs { last: Some(-1), ..PageArgs::default() })]
fn an_invalid_argument_is_a_400_problem(#[case] args: PageArgs) {
    let problem = window(&args, 10).unwrap_err();

    assert_eq!(problem.status, 400);
}
