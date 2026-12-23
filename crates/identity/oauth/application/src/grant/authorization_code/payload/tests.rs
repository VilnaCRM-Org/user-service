use super::*;

#[test]
fn the_keys_follow_the_order_of_league() {
    let payload = CodePayload {
        client_id: "AuthCodeId".to_owned(),
        redirect_uri: Some("https://example.com".to_owned()),
        auth_code_id: Some("abc".to_owned()),
        scopes: vec!["email".to_owned()],
        user_id: Some("user@example.com".to_owned()),
        account_id: None,
        credentials_epoch: None,
        expire_time: 1_000,
        code_challenge: None,
        code_challenge_method: None,
    };

    assert_eq!(
        serde_json::to_string(&payload).unwrap(),
        r#"{"client_id":"AuthCodeId","redirect_uri":"https://example.com","auth_code_id":"abc","scopes":["email"],"user_id":"user@example.com","expire_time":1000,"code_challenge":null,"code_challenge_method":null}"#
    );
}

#[test]
fn a_payload_with_missing_keys_still_reads() {
    let payload: CodePayload = serde_json::from_str(r#"{"client_id":"x"}"#).unwrap();

    assert_eq!(payload.client_id, "x");
    assert_eq!(payload.auth_code_id, None);
    assert_eq!(payload.scopes, Vec::<String>::new());
    assert_eq!(
        (payload.account_id, payload.credentials_epoch),
        (None, None)
    );
}

#[test]
fn the_account_of_the_code_is_written_before_the_expiry() {
    let payload = CodePayload {
        account_id: Some("account-1".to_owned()),
        credentials_epoch: Some(2),
        ..serde_json::from_str(r#"{"expire_time":1}"#).unwrap()
    };

    let text = serde_json::to_string(&payload).unwrap();

    assert!(text.contains(r#""account_id":"account-1","credentials_epoch":2,"expire_time":1"#));
}
