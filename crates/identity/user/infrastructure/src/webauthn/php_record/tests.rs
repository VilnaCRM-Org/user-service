use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use serde_json::json;
use user_domain::passkey::Backup;
use uuid::Uuid;

use super::import;

const AAGUID: &str = "adce0002-35bc-c60a-648b-0b25f1f05503";

fn record(overrides: &serde_json::Value) -> String {
    let mut record = json!({
        "publicKeyCredentialId": URL_SAFE_NO_PAD.encode(b"credential-id"),
        "type": "public-key",
        "transports": ["internal", "hybrid"],
        "attestationType": "none",
        "trustPath": { "type": "Webauthn\\TrustPath\\EmptyTrustPath" },
        "aaguid": AAGUID,
        "credentialPublicKey": URL_SAFE_NO_PAD.encode([0xA5, 0x01, 0x02]),
        "userHandle": URL_SAFE_NO_PAD.encode(b"0192a3b4-0000-7000-8000-000000000001"),
        "counter": 42,
        "backupEligible": true,
        "backupStatus": true,
        "uvInitialized": false,
    });
    for (key, value) in overrides.as_object().unwrap() {
        record[key] = value.clone();
    }
    record.to_string()
}

#[test]
fn a_php_record_becomes_the_columns_of_a_credential() {
    let imported = import(&record(&json!({}))).unwrap();

    assert_eq!(
        imported.credential_id,
        URL_SAFE_NO_PAD.encode(b"credential-id")
    );
    assert_eq!(imported.public_key, vec![0xA5, 0x01, 0x02]);
    assert_eq!(imported.sign_count, 42);
    assert_eq!(imported.transports, ["internal", "hybrid"]);
    assert_eq!(imported.aaguid, Uuid::parse_str(AAGUID).unwrap());
    assert_eq!(imported.attestation_type, "none");
    assert_eq!(
        imported.backup,
        Backup {
            eligible: true,
            status: true
        }
    );
    assert!(!imported.uv_initialized);
    assert_eq!(
        imported.user_handle,
        b"0192a3b4-0000-7000-8000-000000000001"
    );
}

#[test]
fn the_flags_php_left_out_default_to_no_backup_and_a_verified_user() {
    let mut value: serde_json::Value = serde_json::from_str(&record(&json!({}))).unwrap();
    let object = value.as_object_mut().unwrap();
    for key in [
        "backupEligible",
        "backupStatus",
        "uvInitialized",
        "transports",
    ] {
        object.remove(key);
    }

    let imported = import(&value.to_string()).unwrap();

    assert_eq!(
        imported.backup,
        Backup {
            eligible: false,
            status: false
        }
    );
    assert!(imported.uv_initialized);
    assert_eq!(imported.transports, Vec::<String>::new());
}

#[test]
fn padded_base64url_is_read_and_the_credential_id_is_written_without_padding() {
    let padded = URL_SAFE.encode([0xFB, 0xFF]);

    let imported = import(&record(&json!({ "publicKeyCredentialId": padded }))).unwrap();

    assert_eq!(imported.credential_id, "-_8");
}

#[test]
fn a_record_that_is_not_one_cannot_be_imported() {
    for broken in [
        "not json".to_owned(),
        "{}".to_owned(),
        record(&json!({ "publicKeyCredentialId": "***" })),
        record(&json!({ "credentialPublicKey": "***" })),
        record(&json!({ "userHandle": "***" })),
        record(&json!({ "aaguid": "not-a-uuid" })),
        record(&json!({ "counter": -1 })),
    ] {
        let error = import(&broken).unwrap_err();

        assert!(
            error
                .to_string()
                .starts_with("the PHP credential record cannot be imported: "),
            "{error}"
        );
    }
}
