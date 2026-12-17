use super::*;

#[test]
fn the_owner_is_named_by_its_identifier() {
    assert_eq!(
        ResourceOwner::new("owner@example.com".to_owned()).identifier(),
        "owner@example.com"
    );
}

#[test]
fn the_refusals_describe_themselves() {
    assert_eq!(
        OwnerError::Unauthenticated("Authentication required.").to_string(),
        "Authentication required."
    );
    assert_eq!(
        OwnerError::Unavailable.to_string(),
        "the resource owner could not be resolved"
    );
}
