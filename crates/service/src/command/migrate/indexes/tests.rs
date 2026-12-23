use rstest::rstest;

use super::{InvalidIndex, repair_message};

fn index(name: &str) -> InvalidIndex {
    InvalidIndex {
        name: name.to_owned(),
        leftover: false,
        building: false,
    }
}

fn building(name: &str) -> InvalidIndex {
    InvalidIndex {
        building: true,
        ..index(name)
    }
}

fn leftover(name: &str) -> InvalidIndex {
    InvalidIndex {
        leftover: true,
        ..index(name)
    }
}

#[rstest]
#[case::none(vec![], None)]
#[case::only_building(vec![building("public.a")], None)]
#[case::broken_and_leftover(
    vec![
        index("public.a"),
        building("public.b"),
        leftover("public.a_ccnew"),
    ],
    Some(
        "invalid index public.a, PostgreSQL does not use it: repair it over the migration \
         connection with `REINDEX INDEX CONCURRENTLY public.a;`; invalid index public.a_ccnew, \
         PostgreSQL does not use it: repair it over the migration connection with \
         `DROP INDEX CONCURRENTLY public.a_ccnew;`"
    )
)]
fn every_broken_index_is_named_with_its_repair(
    #[case] indexes: Vec<InvalidIndex>,
    #[case] expected: Option<&str>,
) {
    assert_eq!(repair_message(&indexes).as_deref(), expected);
}
