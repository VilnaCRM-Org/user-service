use super::{
    MessagingError, NoTraceContext, RECORD_MAX_BYTES, RecordTooLarge, TraceContext as _,
    check_record_size,
};

#[test]
fn the_failures_of_the_broker_have_distinct_messages() {
    assert_eq!(
        MessagingError::Unavailable.to_string(),
        "the message broker is unavailable"
    );
    assert_eq!(
        MessagingError::Rejected.to_string(),
        "the message broker refused the record"
    );
}

#[test]
fn an_event_of_exactly_the_limit_is_accepted_and_one_byte_more_is_not() {
    let trace = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    let value = vec![0_u8; RECORD_MAX_BYTES - trace.len()];

    assert_eq!(check_record_size(&value, Some(trace)), Ok(()));
    let longer = vec![0_u8; value.len() + 1];
    assert_eq!(
        check_record_size(&longer, Some(trace)),
        Err(RecordTooLarge {
            size: RECORD_MAX_BYTES + 1,
            limit: RECORD_MAX_BYTES,
        })
    );
    assert_eq!(check_record_size(&longer, None), Ok(()));
}

#[test]
fn a_refusal_names_the_size_and_the_limit() {
    let error = check_record_size(&vec![0_u8; RECORD_MAX_BYTES + 1], None).unwrap_err();

    assert_eq!(
        error.to_string(),
        "the event is 65537 bytes, above the limit of 65536"
    );
}

#[test]
fn a_process_without_traces_has_no_trace_context() {
    assert_eq!(NoTraceContext.trace_parent(), None);
}
