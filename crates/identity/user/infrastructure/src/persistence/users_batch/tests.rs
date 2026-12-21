use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

use sqlx::error::{DatabaseError, ErrorKind};
use sqlx::postgres::PgPoolOptions;
use user_domain::user::UserRepositoryError;

use shared_infrastructure::mail::{AppendError, CipherError};

use super::{
    BatchError, Entry, NORMALIZED_EMAIL_INDEX, duplicate, first_refused, is_duplicate_email,
    refusal,
};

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

#[test]
fn a_lookup_that_finds_an_owned_address_refuses_it() {
    let entries = [
        entry(1, "a@example.com", "a@example.com"),
        entry(2, "b@example.com", "B@Example.com"),
    ];

    assert_eq!(
        refusal(&entries, Ok(vec!["b@example.com".to_owned()])),
        UserRepositoryError::DuplicateEmail {
            email: "B@Example.com".to_owned(),
        }
    );
}

#[test]
fn a_lookup_that_finds_no_owned_address_reports_unavailable() {
    let entries = [entry(1, "a@example.com", "a@example.com")];

    assert_eq!(
        refusal(&entries, Ok(Vec::new())),
        UserRepositoryError::Unavailable
    );
}

#[test]
fn a_failed_lookup_reports_unavailable() {
    let entries = [entry(1, "a@example.com", "a@example.com")];

    assert_eq!(
        refusal(&entries, Err(sqlx::Error::PoolTimedOut)),
        UserRepositoryError::Unavailable
    );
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

/// A database error that names the constraint it violated.
#[derive(Debug)]
struct Violation(Option<&'static str>);

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("violation")
    }
}

impl std::error::Error for Violation {}

impl DatabaseError for Violation {
    fn message(&self) -> &'static str {
        "violation"
    }

    fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        self
    }

    fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
        self
    }

    fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
        self
    }

    fn kind(&self) -> ErrorKind {
        ErrorKind::UniqueViolation
    }

    fn constraint(&self) -> Option<&str> {
        self.0
    }
}

fn violation_of(constraint: Option<&'static str>) -> BatchError {
    BatchError::from(sqlx::Error::Database(Box::new(Violation(constraint))))
}

#[test]
fn only_a_violation_of_the_email_index_is_a_duplicate() {
    assert!(is_duplicate_email(&violation_of(Some(
        NORMALIZED_EMAIL_INDEX
    ))));
    assert!(!is_duplicate_email(&violation_of(Some("users_pkey"))));
    assert!(!is_duplicate_email(&violation_of(None)));
}

#[test]
fn an_error_that_is_not_from_the_database_server_is_no_duplicate() {
    let error = BatchError::from(sqlx::Error::RowNotFound);

    assert!(!is_duplicate_email(&error));
    assert_eq!(
        error.to_string(),
        "no rows returned by a query that expected to return at least one row"
    );
}
