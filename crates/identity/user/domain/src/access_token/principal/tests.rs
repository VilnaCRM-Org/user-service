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

#[test]
fn a_principal_holds_the_scopes_it_was_given_and_none_otherwise() {
    let bare = principal(&[ROLE_SERVICE]);
    let scoped = principal(&[ROLE_SERVICE]).with_scopes(vec![SCOPE_USERS_CREATE.to_owned()]);

    assert_eq!(bare.scopes(), Vec::<String>::new());
    assert!(!bare.has_scope(SCOPE_USERS_CREATE));
    assert_eq!(scoped.scopes(), [SCOPE_USERS_CREATE.to_owned()]);
    assert!(scoped.has_scope(SCOPE_USERS_CREATE));
    assert!(!scoped.has_scope("email"));
}
