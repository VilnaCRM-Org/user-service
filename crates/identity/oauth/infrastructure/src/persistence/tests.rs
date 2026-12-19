use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::repository::OAuthStoreError;
use time::OffsetDateTime;

use super::{column_time, instant, store_failed, stored_invalid};

#[test]
fn an_instant_survives_the_column() {
    let moment = UNIX_EPOCH + Duration::from_hours(500_000);

    assert_eq!(column_time(moment).unix_timestamp(), 1_800_000_000);
    assert_eq!(instant(column_time(moment)), moment);
    assert_eq!(instant(OffsetDateTime::UNIX_EPOCH), UNIX_EPOCH);
}

#[test]
fn a_database_failure_becomes_the_error_of_the_port() {
    assert_eq!(store_failed(&sqlx::Error::PoolTimedOut), OAuthStoreError);
}

#[test]
fn a_stored_value_that_is_refused_is_a_decoding_error() {
    let error = stored_invalid(OAuthStoreError);

    assert!(matches!(error, sqlx::Error::Decode(_)));
}
