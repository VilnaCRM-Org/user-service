use super::{SUCCESS_ID, SUCCESS_IRI, SignOutAllUserPayload};

#[test]
fn the_payload_is_the_success_payload_of_php() {
    let payload = SignOutAllUserPayload::of(Some("abc".to_owned()));

    let data = payload.user.unwrap();
    assert_eq!(data.id.as_str(), SUCCESS_IRI);
    assert_eq!(data.raw_id, SUCCESS_ID);
    assert!(data.success);
    assert_eq!(payload.client_mutation_id.as_deref(), Some("abc"));
}

#[test]
fn the_client_mutation_id_may_be_absent() {
    assert_eq!(SignOutAllUserPayload::of(None).client_mutation_id, None);
}
