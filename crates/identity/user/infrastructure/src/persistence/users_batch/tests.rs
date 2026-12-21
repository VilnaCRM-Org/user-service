use std::collections::HashSet;
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use user_domain::user::UserRepositoryError;

use shared_infrastructure::mail::{AppendError, CipherError};

use super::{BatchError, Entry, duplicate, first_refused, is_duplicate_email};

fn entry(number: u128, normalized: &'static str, email: &'static str) -> Entry<'static> {
    Entry {
        id: uuid::Uuid::from_u128(number),
        normalized,
        email,
    }
}

#[test]
fn an_address_that_an_account_owns_is_the_first_refused() {
    let entries = [
        entry(1, "a@example.com", "a@example.com"),
        entry(2, "b@example.com", "B@Example.com"),
        entry(3, "c@example.com", "c@example.com"),
    ];
    let owned = HashSet::from(["b@example.com", "c@example.com"]);

    assert_eq!(first_refused(&entries, &owned), Some("B@Example.com"));
}

#[test]
fn an_address_that_an_earlier_entry_holds_is_refused_in_the_later_one() {
    let entries = [
        entry(1, "a@example.com", "a@example.com"),
        entry(2, "a@example.com", "A@EXAMPLE.com"),
    ];

    assert_eq!(
        first_refused(&entries, &HashSet::new()),
        Some("A@EXAMPLE.com")
    );
}

#[test]
fn a_batch_without_a_clash_refuses_nothing() {
    let entries = [
        entry(1, "a@example.com", "a@example.com"),
        entry(2, "b@example.com", "b@example.com"),
    ];

    assert_eq!(first_refused(&entries, &HashSet::new()), None);
}

#[tokio::test]
async fn a_database_that_fails_the_lookup_reports_unavailable() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap();
    let entries = [entry(1, "a@example.com", "a@example.com")];

    assert_eq!(
        duplicate(&pool, &entries).await,
        UserRepositoryError::Unavailable
    );
}

#[test]
fn a_payload_that_cannot_be_sealed_is_no_duplicate_and_reads_as_the_cipher_failure() {
    let error = BatchError::from(AppendError::Cipher(CipherError::Encrypt));

    assert!(!is_duplicate_email(&error));
    assert_eq!(error.to_string(), "the mail payload could not be encrypted");
}

#[test]
fn a_database_error_without_the_email_index_is_no_duplicate() {
    let error = BatchError::from(sqlx::Error::RowNotFound);

    assert!(!is_duplicate_email(&error));
    assert_eq!(
        error.to_string(),
        "no rows returned by a query that expected to return at least one row"
    );
}
