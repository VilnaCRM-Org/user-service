use serde_json::{Value, json};

use super::{
    CODE_MISSING_FIELD, CODE_UNEXPECTED_FIELD, DETAIL_NOT_TEXT, Entries, check_entries, check_shape,
};

fn entry(email: &str) -> Value {
    json!({"email": email, "initials": "name surname", "password": "passWORD1"})
}

fn messages(users: &[Value], max: usize) -> Vec<String> {
    check_shape(users, max)
        .unwrap_err()
        .into_iter()
        .map(|violation| {
            assert_eq!(violation.property_path, "users");
            violation.message
        })
        .collect()
}

#[test]
fn an_empty_batch_is_refused() {
    assert_eq!(messages(&[], 100), ["batch.empty"]);
}

#[test]
fn a_batch_over_the_maximum_names_the_maximum() {
    let users = [entry("a@b.co"), entry("c@d.co")];
    assert_eq!(messages(&users, 1), ["batch.too_large?max=1"]);
    assert!(check_shape(&users, 2).is_ok());
}

#[test]
fn an_entry_without_a_usable_address_is_missing_an_email() {
    let users = [
        json!("text"),
        json!({"initials": "x"}),
        json!({"email": 5}),
        json!({"email": "  "}),
    ];
    assert_eq!(messages(&users, 100), ["batch.email.missing"]);
}

#[test]
fn an_address_twice_is_a_duplicate_whatever_its_case_and_blanks() {
    let users = [entry("a@b.co"), entry(" A@B.co ")];
    assert_eq!(messages(&users, 100), ["batch.email.duplicate"]);
}

#[test]
fn a_missing_address_and_a_duplicate_are_both_reported_in_that_order() {
    let users = [entry("a@b.co"), entry("a@b.co"), json!(null)];
    assert_eq!(
        messages(&users, 100),
        ["batch.email.missing", "batch.email.duplicate"]
    );
}

fn entries(users: &[Value]) -> Entries {
    Entries::read(users)
}

#[test]
fn the_entries_are_read_in_order() {
    let read = entries(&[entry("A@b.co"), entry("c@d.co")]);

    assert_eq!(read.len(), 2);
    assert!(!read.is_empty());
    assert_eq!(read.emails().collect::<Vec<_>>(), ["A@b.co", "c@d.co"]);
    assert!(Entries::read(&[]).is_empty());
}

#[test]
fn valid_entries_come_back_as_registrations() {
    let read = entries(&[entry("A@b.co"), entry("c@d.co")]);

    let valid = check_entries(&read, &[false, false]).unwrap();

    assert_eq!(valid.len(), 2);
    assert_eq!(valid[0].email, "A@b.co");
    assert_eq!(valid[1].initials.as_str(), "name surname");
}

fn violations_of(users: &[Value], taken: &[bool]) -> Vec<(String, String, String)> {
    let problem = check_entries(&entries(users), taken).unwrap_err();
    assert_eq!(problem.status, 422);
    problem
        .violations
        .into_iter()
        .map(|violation| {
            (
                violation.property_path,
                violation.message,
                violation.code.unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn the_violations_name_the_entry_that_broke_a_rule() {
    let users = [
        entry("a@b.co"),
        json!({"email": "test", "initials": "name surname", "password": "passWORD1"}),
    ];

    let found = violations_of(&users, &[false, false]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "users[1].email");
    assert_eq!(found[0].1, "email.invalid");
}

#[test]
fn an_address_that_an_account_owns_is_reported_for_its_entry() {
    let found = violations_of(&[entry("a@b.co")], &[true]);

    assert_eq!(
        found,
        [(
            "users[0].email".to_owned(),
            "email.not.unique".to_owned(),
            "EMAIL_ALREADY_REGISTERED".to_owned()
        )]
    );
}

#[test]
fn a_missing_field_and_an_unexpected_one_are_reported() {
    let users = [json!({"email": "a@b.co", "initials": "ab", "extra": 1})];

    let found = violations_of(&users, &[false]);

    assert_eq!(
        found,
        [
            (
                "users[0].extra".to_owned(),
                "field.unexpected".to_owned(),
                CODE_UNEXPECTED_FIELD.to_owned()
            ),
            (
                "users[0].password".to_owned(),
                "field.missing".to_owned(),
                CODE_MISSING_FIELD.to_owned()
            ),
        ]
    );
}

#[test]
fn the_rules_of_every_entry_are_checked_together() {
    let users = [
        json!({"email": "a@b.co", "initials": " ", "password": "passWORD1"}),
        json!({"email": "c@d.co", "initials": "ab", "password": "password1"}),
    ];

    let found = violations_of(&users, &[false, false]);

    let paths: Vec<&str> = found.iter().map(|one| one.0.as_str()).collect();
    assert_eq!(paths, ["users[0].initials", "users[1].password"]);
}

#[test]
fn initials_or_a_password_that_is_no_text_answer_400_once_the_rules_hold() {
    let users = [json!({"email": "a@b.co", "initials": 5, "password": "passWORD1"})];

    let problem = check_entries(&entries(&users), &[false]).unwrap_err();

    assert_eq!(problem.status, 400);
    assert_eq!(problem.detail.as_deref(), Some(DETAIL_NOT_TEXT));
}

#[test]
fn a_rule_that_is_broken_wins_over_a_field_that_is_no_text() {
    let users = [json!({"email": "test", "initials": 5, "password": "passWORD1"})];

    let found = violations_of(&users, &[false]);

    assert_eq!(found[0].0, "users[0].email");
}

#[test]
fn a_violation_of_the_batch_has_no_code_as_in_php() {
    let found = check_shape(&[], 2).unwrap_err();

    assert_eq!(found.len(), 1);
    assert_eq!(
        found.first().and_then(|violation| violation.code.clone()),
        None
    );
}
