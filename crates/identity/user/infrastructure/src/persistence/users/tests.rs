use std::fmt;
use std::time::Duration;

use shared_domain::Uuid;
use sqlx::PgPool;
use sqlx::error::{DatabaseError, ErrorKind};
use sqlx::postgres::PgPoolOptions;
use user_domain::user::{SavedUser, User, UserRecord, UserRepository as _, UserRepositoryError};

use super::{NORMALIZED_EMAIL_INDEX, PgUserRepository, is_duplicate_email, write_failed};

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

fn violation_of(constraint: Option<&'static str>) -> sqlx::Error {
    sqlx::Error::Database(Box::new(Violation(constraint)))
}

fn user() -> User {
    User::restore(UserRecord {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(1)),
        email: "A@Example.com".to_owned(),
        initials: "AB".to_owned(),
        password_hash: "hash".to_owned(),
        confirmed: false,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: None,
        pending_email: None,
        avatar_key: None,
    })
}

/// A pool whose database is not there: every statement fails.
fn unreachable_pool() -> PgPool {
    PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap()
}

#[test]
fn the_index_name_is_the_one_the_migration_creates() {
    assert_eq!(NORMALIZED_EMAIL_INDEX, "uniq_users_normalized_email");
}

#[test]
fn only_the_violation_of_the_address_index_is_a_duplicate() {
    assert!(is_duplicate_email(&violation_of(Some(
        "uniq_users_normalized_email"
    ))));
    assert!(!is_duplicate_email(&violation_of(Some("users_pkey"))));
    assert!(!is_duplicate_email(&violation_of(None)));
    assert!(!is_duplicate_email(&sqlx::Error::PoolTimedOut));
}

#[test]
fn a_duplicate_names_the_address_and_any_other_failure_is_unavailable() {
    assert_eq!(
        write_failed(
            &violation_of(Some("uniq_users_normalized_email")),
            "A@Example.com"
        ),
        UserRepositoryError::DuplicateEmail {
            email: "A@Example.com".to_owned()
        }
    );
    assert_eq!(
        write_failed(&sqlx::Error::PoolTimedOut, "A@Example.com"),
        UserRepositoryError::Unavailable
    );
}

#[tokio::test]
async fn a_malformed_id_finds_nobody_without_touching_the_database() {
    let users = PgUserRepository::new(unreachable_pool());

    assert!(users.find_by_id("not-a-uuid").await.unwrap().is_none());
    assert!(users.find_by_id("").await.unwrap().is_none());
}

#[tokio::test]
async fn addresses_that_normalise_to_nothing_find_nobody_without_touching_the_database() {
    let users = PgUserRepository::new(unreachable_pool());

    assert!(users.find_by_emails(&[]).await.unwrap().is_empty());
    assert!(
        users
            .find_by_emails(&["  ".to_owned()])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        users
            .find_by_email_case_insensitive("\t")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn every_operation_reports_a_failed_database_as_unavailable() {
    let users = PgUserRepository::new(unreachable_pool());
    let id = uuid::Uuid::from_u128(1).to_string();

    assert_eq!(
        users.save(&user()).await,
        Err::<SavedUser, _>(UserRepositoryError::Unavailable)
    );
    assert_eq!(
        users.delete(&user()).await,
        Err(UserRepositoryError::Unavailable)
    );
    assert_eq!(
        users.find_by_id(&id).await.unwrap_err(),
        UserRepositoryError::Unavailable
    );
    assert_eq!(
        users.find_by_email("a@example.com").await.unwrap_err(),
        UserRepositoryError::Unavailable
    );
    assert_eq!(
        users
            .find_by_email_case_insensitive("a@example.com")
            .await
            .unwrap_err(),
        UserRepositoryError::Unavailable
    );
    assert_eq!(
        users
            .find_by_emails(&["a@example.com".to_owned()])
            .await
            .unwrap_err(),
        UserRepositoryError::Unavailable
    );
}
