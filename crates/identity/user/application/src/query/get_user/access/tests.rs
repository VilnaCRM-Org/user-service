use test_support::users::record;
use user_domain::access_token::{Principal, ROLE_SERVICE, ROLE_USER};
use user_domain::user::User;

use super::{owns, user_role};

const ID: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn principal(subject: &str, role: &str) -> Principal {
    Principal::new(subject.to_owned(), None, vec![role.to_owned()])
}

#[test]
fn only_a_user_role_passes_the_role_check() {
    let user = principal(ID, ROLE_USER);
    let service = principal(ID, ROLE_SERVICE);

    assert_eq!(user_role(Some(&user)), Some(&user));
    assert_eq!(user_role(Some(&service)), None);
    assert_eq!(user_role(None), None);
}

#[test]
fn only_the_owner_with_the_user_role_owns_the_record() {
    let user = User::restore(record(ID, "a@example.com"));

    assert!(owns(Some(&principal(ID, ROLE_USER)), &user));
    assert!(!owns(Some(&principal("other", ROLE_USER)), &user));
    assert!(!owns(Some(&principal(ID, ROLE_SERVICE)), &user));
    assert!(!owns(None, &user));
}
