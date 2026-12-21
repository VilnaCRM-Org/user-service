use axum::http::Uri;
use serde_json::{Value, json};

use super::{Page, link};
use crate::http::get_user::document::UserOutput;

fn user(id: &str) -> UserOutput {
    UserOutput {
        id: id.to_owned(),
        email: format!("{id}@example.com"),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: None,
    }
}

fn uri(text: &str) -> Uri {
    text.parse().unwrap()
}

#[test]
fn a_page_cuts_its_members() {
    let users = [user("a"), user("b"), user("c")];

    let second = Page::new(2, 2).cut(&users);
    let beyond = Page::new(3, 2).cut(&users);
    let all = Page::new(1, 100).cut(&users);

    assert_eq!(second.len(), 1);
    assert_eq!(second.first().map(|user| user.id.as_str()), Some("c"));
    assert_eq!(beyond.len(), 0);
    assert_eq!(all.len(), 3);
}

#[test]
fn a_huge_page_number_cuts_nothing_and_does_not_overflow() {
    assert_eq!(
        Page::new(u64::from(u32::MAX), 100).cut(&[user("a")]).len(),
        0
    );
    assert_eq!(
        Page::new(9_223_372_036_854_775_807_u64, 100)
            .cut(&[user("a")])
            .len(),
        0
    );
    assert_eq!(Page::new(u64::MAX, 100).cut(&[user("a")]).len(), 0);
}

#[test]
fn a_link_replaces_the_page_and_keeps_the_other_parameters_in_place() {
    assert_eq!(
        link(&uri("/api/users?itemsPerPage=10&page=3&partial=true"), 1),
        "/api/users?itemsPerPage=10&page=1&partial=true"
    );
    assert_eq!(
        link(&uri("/api/users?itemsPerPage=10"), 2),
        "/api/users?itemsPerPage=10&page=2"
    );
    assert_eq!(link(&uri("/api/users"), 1), "/api/users?page=1");
    assert_eq!(link(&uri("/api/users?&page=2&"), 1), "/api/users?page=1");
}

fn document(request: &str, users: &[UserOutput], page: Page) -> Value {
    serde_json::to_value(page.collection(&uri(request), users)).unwrap()
}

#[test]
fn the_collection_of_the_first_page_has_no_previous_or_next_link() {
    let users = [user("a")];

    let body = document(
        "/api/users?page=1&itemsPerPage=10",
        &users,
        Page::new(1, 10),
    );

    assert_eq!(
        body,
        json!({
            "@context": "/api/contexts/User",
            "@id": "/api/users",
            "@type": "Collection",
            "totalItems": 1,
            "member": [{
                "@id": "/api/users/a",
                "@type": "User",
                "id": "a",
                "email": "a@example.com",
                "initials": "AB",
                "confirmed": true,
                "hasPassword": true,
                "pendingEmail": null,
                "twoFactorEnabled": false,
                "avatarUrl": null
            }],
            "view": {
                "@id": "/api/users?page=1&itemsPerPage=10",
                "@type": "PartialCollectionView",
                "first": "/api/users?page=1&itemsPerPage=10",
                "last": "/api/users?page=1&itemsPerPage=10"
            }
        })
    );
}

#[test]
fn an_empty_collection_has_one_page() {
    let body = document("/api/users", &[], Page::new(1, 30));

    assert_eq!(body["totalItems"], 0);
    assert_eq!(body["member"], json!([]));
    assert_eq!(body["view"]["last"], "/api/users?page=1");
}

#[test]
fn a_later_page_links_back_and_a_middle_page_links_forward() {
    let users = [user("a"), user("b"), user("c")];

    let beyond = document("/api/users?page=3&itemsPerPage=2", &users, Page::new(3, 2));
    let first = document("/api/users?page=1&itemsPerPage=2", &users, Page::new(1, 2));

    assert_eq!(beyond["member"], json!([]));
    assert_eq!(
        beyond["view"]["previous"],
        "/api/users?page=2&itemsPerPage=2"
    );
    assert!(beyond["view"].get("next").is_none());
    assert_eq!(first["view"]["next"], "/api/users?page=2&itemsPerPage=2");
    assert_eq!(first["view"]["last"], "/api/users?page=2&itemsPerPage=2");
    assert!(first["view"].get("previous").is_none());
}
