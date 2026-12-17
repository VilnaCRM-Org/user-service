use super::*;

fn principal(roles: &[&str]) -> Principal {
    Principal::new(
        "user-1".to_owned(),
        Some("session-1".to_owned()),
        roles.iter().map(|role| (*role).to_owned()).collect(),
    )
}

#[test]
fn a_principal_exposes_what_it_was_built_from() {
    let principal = principal(&[ROLE_USER]);

    assert_eq!(principal.subject(), "user-1");
    assert_eq!(principal.session_id(), Some("session-1"));
    assert_eq!(principal.roles(), [ROLE_USER.to_owned()]);
}

#[test]
fn a_principal_without_a_session_has_none() {
    let principal = Principal::new("svc".to_owned(), None, vec![ROLE_SERVICE.to_owned()]);

    assert_eq!(principal.session_id(), None);
}

#[test]
fn a_principal_holds_exactly_the_roles_it_carries() {
    let principal = principal(&[ROLE_USER]);

    assert!(principal.has_role(ROLE_USER));
    assert!(!principal.has_role(ROLE_SERVICE));
}
