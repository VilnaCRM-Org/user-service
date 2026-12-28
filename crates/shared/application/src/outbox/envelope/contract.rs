//! The envelope against the contract in `contracts/event-envelope/`.

use std::path::PathBuf;

use rstest::rstest;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use shared_domain::port::messaging::RECORD_MAX_BYTES;

use super::event_message;
use super::tests::happened;

fn contract(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/event-envelope")
        .join(file);
    std::fs::read_to_string(path).unwrap()
}

/// Read only to refuse a member that appears twice, which a `Value` silently accepts. What has to
/// be there is for the schema to say.
#[derive(Deserialize)]
struct Members {
    #[serde(rename = "id")]
    _id: Option<IgnoredAny>,
    #[serde(rename = "data")]
    _data: Option<IgnoredAny>,
}

fn accepts(value: &str) -> bool {
    let validator =
        jsonschema::validator_for(&serde_json::from_str(&contract("schema.json")).unwrap())
            .unwrap();
    serde_json::from_str::<Members>(value).is_ok()
        && serde_json::from_str::<Value>(value).is_ok_and(|envelope| validator.is_valid(&envelope))
}

#[test]
fn the_schema_agrees_with_every_sample_of_the_manifest() {
    let manifest: Value = serde_json::from_str(&contract("manifest.json")).unwrap();
    let samples = manifest["samples"].as_array().unwrap();

    for sample in samples {
        let file = sample["file"].as_str().unwrap();
        assert_eq!(
            accepts(&contract(file)),
            sample["accepted"].as_bool().unwrap(),
            "{file}"
        );
    }
    assert_eq!(samples.len(), 14);
    assert_eq!(manifest["maxDataBytes"], json!(RECORD_MAX_BYTES));
}

#[test]
fn a_produced_envelope_conforms() {
    let message = event_message(
        "topic",
        &happened("thing.created"),
        &json!({"id": "1"}),
        None,
    )
    .unwrap();

    assert!(accepts(&message.payload), "{}", message.payload);
}

#[rstest]
#[case::id("id")]
#[case::event_type("type")]
#[case::occurred_at("occurredAt")]
#[case::data("data")]
fn every_member_of_the_envelope_is_required(#[case] member: &str) {
    let mut envelope: Value = serde_json::from_str(&contract("valid/minimal.json")).unwrap();
    envelope.as_object_mut().unwrap().remove(member);

    assert!(!accepts(&envelope.to_string()), "{member}");
}
