use super::decode;

#[test]
fn a_column_that_cannot_be_decoded_is_a_decode_failure_with_its_cause() {
    let cause = "x".parse::<u32>().unwrap_err();

    let error = decode(cause.clone());

    assert!(matches!(error, sqlx::Error::Decode(_)));
    assert_eq!(
        error.to_string(),
        format!("error occurred while decoding: {cause}")
    );
}
