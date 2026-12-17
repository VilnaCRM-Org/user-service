use async_graphql::{ScalarType as _, Value};

use super::Iterable;

#[test]
fn any_value_is_read_and_written_as_it_is() {
    let list = Value::List(vec![Value::from("a"), Value::from(1)]);
    let parsed = Iterable::parse(list.clone()).unwrap();
    assert_eq!(parsed, Iterable(list.clone()));
    assert_eq!(parsed.to_value(), list);
}
