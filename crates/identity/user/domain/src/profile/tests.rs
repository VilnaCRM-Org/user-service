use shared_domain::{Classified as _, ErrorClass};

use std::time::Duration;

use super::{EventsFailed, ProfileError};
use crate::confirmation::{MailLimitScope, SignupMailLimitReached};

#[test]
fn a_failed_event_is_an_internal_error_and_a_failed_store_a_transient_one() {
    assert_eq!(
        ProfileError::from(EventsFailed).class(),
        ErrorClass::Internal
    );
    assert_eq!(ProfileError::Unavailable.class(), ErrorClass::Transient);
    assert_eq!(
        ProfileError::from(SignupMailLimitReached {
            scope: MailLimitScope::Everyone,
            retry_after: Duration::from_mins(1),
        })
        .class(),
        ErrorClass::Transient
    );
    assert_eq!(
        ProfileError::CredentialsChanged.class(),
        ErrorClass::Conflict
    );
}

#[test]
fn the_errors_say_what_failed_without_a_cause() {
    assert_eq!(
        ProfileError::from(EventsFailed).to_string(),
        "an event of the profile update could not be written"
    );
    assert_eq!(
        ProfileError::Unavailable.to_string(),
        "the profile store is unavailable"
    );
}
