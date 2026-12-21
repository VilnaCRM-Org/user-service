use std::sync::Arc;

use test_support::id::SequenceUuidGenerator;
use user_domain::two_factor::recovery_code::{COUNT, is_valid_format};

use super::RecoveryCodeIssuer;
use crate::command::two_factor::doubles::{CountingCodes, PrefixHasher, USER_ID};

fn issuer(failing: bool) -> RecoveryCodeIssuer {
    RecoveryCodeIssuer::new(
        Arc::new(CountingCodes::default()),
        Arc::new(PrefixHasher {
            failing,
            ..PrefixHasher::default()
        }),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    )
}

#[tokio::test]
async fn a_batch_has_eight_codes_in_the_clear_and_eight_hashed_rows() {
    let issued = issuer(false).issue(USER_ID).await.unwrap();

    assert_eq!(issued.plain.len(), COUNT);
    assert!(issued.plain.iter().all(|code| is_valid_format(code)));
    assert_eq!(issued.hashed.len(), COUNT);
    for (plain, row) in issued.plain.iter().zip(&issued.hashed) {
        assert_eq!(row.code_hash, format!("hash:{plain}"));
        assert_eq!(row.user_id, USER_ID);
        assert!(!row.is_used());
    }
    let mut ids: Vec<&str> = issued.hashed.iter().map(|row| row.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), COUNT);
}

#[tokio::test]
async fn a_failing_hasher_returns_nothing() {
    assert!(issuer(true).issue(USER_ID).await.is_err());
}

#[test]
fn the_debug_form_shows_no_code() {
    let issued = super::IssuedCodes {
        plain: vec!["AAAA-0000".to_owned()],
        hashed: Vec::new(),
    };

    assert!(!format!("{issued:?}").contains("AAAA"));
}
