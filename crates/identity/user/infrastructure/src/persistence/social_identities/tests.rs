use std::fmt;

use sqlx::error::{DatabaseError, ErrorKind};
use user_domain::social::SocialIdentityError;

use super::{PROVIDER_ACCOUNT_CONSTRAINT, USER_PROVIDER_CONSTRAINT, failed, link_failed};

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

#[test]
fn the_constraint_that_was_hit_tells_which_rule_the_link_broke() {
    assert_eq!(
        link_failed(&violation_of(Some(PROVIDER_ACCOUNT_CONSTRAINT))),
        SocialIdentityError::ProviderAccountAlreadyLinked
    );
    assert_eq!(
        link_failed(&violation_of(Some(USER_PROVIDER_CONSTRAINT))),
        SocialIdentityError::ProviderAlreadyLinked
    );
}

#[test]
fn any_other_failure_is_the_opaque_unavailable_error() {
    assert_eq!(
        link_failed(&violation_of(Some("social_identities_pkey"))),
        SocialIdentityError::Unavailable
    );
    assert_eq!(
        link_failed(&violation_of(None)),
        SocialIdentityError::Unavailable
    );
    assert_eq!(
        link_failed(&sqlx::Error::PoolTimedOut),
        SocialIdentityError::Unavailable
    );
    assert_eq!(
        failed(&sqlx::Error::PoolClosed),
        SocialIdentityError::Unavailable
    );
}

#[test]
fn the_constraint_names_are_those_of_the_migration() {
    let migration = include_str!(
        "../../../../../../../migrations/20271101000000_create_social_identities.up.sql"
    );
    assert!(migration.contains(PROVIDER_ACCOUNT_CONSTRAINT));
    assert!(migration.contains(USER_PROVIDER_CONSTRAINT));
}
