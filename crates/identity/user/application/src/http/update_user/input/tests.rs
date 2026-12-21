use axum::http::StatusCode;
use shared_application::http::problem::Violation;

use super::{Field, Mode, Sent, check, resolve, resolve_patch};

fn full() -> Sent {
    Sent {
        email: Some("new@example.com".to_owned()),
        initials: Some("New Name".to_owned()),
        old_password: Some("Passw0rd1".to_owned()),
        new_password: Some("NewPassw0rd2".to_owned()),
        two_factor_code: Some("123456".to_owned()),
    }
}

fn found(mode: Mode, sent: &Sent, taken: bool) -> Vec<(String, String)> {
    check(mode, sent, taken)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(
            |Violation {
                 property_path,
                 message,
                 ..
             }| (property_path, message),
        )
        .collect()
}

fn broken(path: &str, message: &str) -> (String, String) {
    (path.to_owned(), message.to_owned())
}

#[test]
fn a_complete_input_passes_in_every_mode() {
    for mode in [Mode::Replace, Mode::Patch, Mode::Mutation] {
        assert!(check(mode, &full(), false).is_ok(), "{mode:?}");
    }
}

#[test]
fn an_empty_put_breaks_the_four_required_rules() {
    let violations = found(Mode::Replace, &Sent::default(), false);

    assert_eq!(
        violations,
        [
            broken("email", "not.blank"),
            broken("initials", "not.blank"),
            broken("oldPassword", "not.blank"),
            broken("newPassword", "not.blank"),
        ]
    );
}

#[test]
fn an_empty_patch_and_an_empty_mutation_break_nothing() {
    assert!(check(Mode::Patch, &Sent::default(), false).is_ok());
    assert!(check(Mode::Mutation, &Sent::default(), false).is_ok());
}

#[test]
fn an_empty_text_is_blank_for_put_and_the_mutation_and_left_to_the_resolver_of_patch() {
    let sent = Sent {
        email: Some(String::new()),
        initials: Some(String::new()),
        ..Sent::default()
    };

    assert_eq!(found(Mode::Replace, &sent, false).len(), 4);
    assert_eq!(
        found(Mode::Mutation, &sent, false),
        [
            broken("email", "not.blank"),
            broken("initials", "not.blank")
        ]
    );
    assert!(check(Mode::Patch, &sent, false).is_ok());
}

#[test]
fn an_empty_password_is_blank_in_every_mode_that_sends_it() {
    let sent = Sent {
        old_password: Some(String::new()),
        new_password: Some(String::new()),
        ..Sent::default()
    };

    assert_eq!(
        found(Mode::Patch, &sent, false),
        [
            broken("oldPassword", "not.blank"),
            broken("newPassword", "not.blank")
        ]
    );
    assert_eq!(
        found(Mode::Mutation, &sent, false),
        [
            broken("password", "not.blank"),
            broken("newPassword", "not.blank")
        ]
    );
}

#[test]
fn a_current_password_of_white_space_only_is_blank() {
    for white_space in ["   ", "\u{A0}\u{3000}", "\t\n"] {
        let sent = Sent {
            old_password: Some(white_space.to_owned()),
            ..Sent::default()
        };

        assert_eq!(
            found(Mode::Patch, &sent, false),
            [broken("oldPassword", "not.blank")],
            "{white_space:?}"
        );
    }
    let kept = Sent {
        old_password: Some(" a ".to_owned()),
        ..Sent::default()
    };
    assert!(check(Mode::Patch, &kept, false).is_ok());
}

#[test]
fn a_current_password_may_break_the_policy_but_not_the_length() {
    let short = Sent {
        old_password: Some("short".to_owned()),
        ..Sent::default()
    };
    let long = Sent {
        old_password: Some("a".repeat(256)),
        ..Sent::default()
    };

    assert!(check(Mode::Patch, &short, false).is_ok());
    assert_eq!(
        found(Mode::Patch, &long, false),
        [broken("oldPassword", "length.max")]
    );
}

#[test]
fn the_address_is_checked_for_its_shape_its_length_and_its_owner() {
    let invalid = Sent {
        email: Some("test".to_owned()),
        ..Sent::default()
    };
    let taken = Sent {
        email: Some("taken@example.com".to_owned()),
        ..Sent::default()
    };

    assert_eq!(
        found(Mode::Patch, &invalid, false),
        [broken("email", "email.invalid")]
    );
    assert_eq!(
        found(Mode::Patch, &taken, true),
        [broken("email", "email.not.unique")]
    );
}

#[test]
fn the_initials_follow_the_policy() {
    let digit = Sent {
        initials: Some("1A".to_owned()),
        ..Sent::default()
    };
    let spaces = Sent {
        initials: Some("  ".to_owned()),
        ..Sent::default()
    };

    assert_eq!(
        found(Mode::Patch, &digit, false),
        [broken("initials", "initials.starts_with_number")]
    );
    assert_eq!(
        found(Mode::Patch, &spaces, false),
        [broken("initials", "initials.spaces")]
    );
}

#[test]
fn a_new_password_follows_the_policy_under_its_own_name() {
    let weak = Sent {
        new_password: Some("password".to_owned()),
        ..Sent::default()
    };
    let long = Sent {
        new_password: Some(format!("A1{}", "a".repeat(63))),
        ..Sent::default()
    };

    assert_eq!(
        found(Mode::Patch, &weak, false),
        [
            broken("newPassword", "password.missing.number"),
            broken("newPassword", "password.missing.uppercase")
        ]
    );
    assert_eq!(
        found(Mode::Replace, &long, false)
            .into_iter()
            .filter(|(path, _)| path == "newPassword")
            .collect::<Vec<_>>(),
        [
            broken("newPassword", "length.max?limit=64"),
            broken("newPassword", "password.invalid.length")
        ]
    );
    assert_eq!(
        found(Mode::Mutation, &long, false),
        [broken("newPassword", "password.invalid.length")]
    );
}

#[test]
fn a_long_second_factor_code_is_refused() {
    let sent = Sent {
        two_factor_code: Some("1".repeat(33)),
        ..Sent::default()
    };

    assert_eq!(
        found(Mode::Patch, &sent, false),
        [broken("twoFactorCode", "length.max?limit=32")]
    );
}

#[test]
fn a_second_factor_code_with_the_null_character_is_refused() {
    let sent = Sent {
        two_factor_code: Some("12\u{0}456".to_owned()),
        ..Sent::default()
    };

    assert_eq!(
        found(Mode::Patch, &sent, false),
        [broken("twoFactorCode", "text.nul")]
    );
}

#[test]
fn put_and_the_mutation_resolve_the_values_as_written() {
    let resolved = resolve(full());

    assert_eq!(resolved.email.as_deref(), Some("new@example.com"));
    assert_eq!(resolved.initials.unwrap().as_str(), "New Name");
    assert_eq!(resolved.new_password.as_deref(), Some("NewPassw0rd2"));
    assert_eq!(resolved.old_password.as_deref(), Some("Passw0rd1"));
    assert_eq!(resolved.two_factor_code.as_deref(), Some("123456"));
    let nothing = resolve(Sent::default());
    assert_eq!(nothing.email, None);
    assert!(nothing.initials.is_none());
    assert_eq!(nothing.new_password, None);
}

#[test]
fn patch_trims_the_values_and_lowers_the_address() {
    let sent = Sent {
        email: Some("New@Example.com\t".to_owned()),
        initials: Some(" New Name ".to_owned()),
        new_password: Some(" NewPassw0rd2 ".to_owned()),
        ..Sent::default()
    };

    let resolved = resolve_patch(sent, None).unwrap();

    assert_eq!(resolved.email.as_deref(), Some("new@example.com"));
    assert_eq!(resolved.initials.unwrap().as_str(), "New Name");
    assert_eq!(resolved.new_password.as_deref(), Some("NewPassw0rd2"));
}

#[test]
fn patch_leaves_the_fields_it_did_not_get() {
    let resolved = resolve_patch(Sent::default(), None).unwrap();

    assert_eq!(resolved.email, None);
    assert!(resolved.initials.is_none());
    assert_eq!(resolved.new_password, None);
}

#[test]
fn patch_refuses_the_field_that_was_an_explicit_null() {
    for field in ["email", "initials", "newPassword"] {
        let problem = resolve_patch(Sent::default(), Some(field)).unwrap_err();

        assert_eq!(problem.status, StatusCode::BAD_REQUEST.as_u16());
        assert_eq!(
            problem.detail.as_deref(),
            Some(format!("{field} must not be null.").as_str())
        );
    }
}

#[test]
fn patch_refuses_a_blank_address_and_blank_initials() {
    for (sent, field) in [
        (
            Sent {
                email: Some(String::new()),
                ..Sent::default()
            },
            "email",
        ),
        (
            Sent {
                initials: Some(String::new()),
                ..Sent::default()
            },
            "initials",
        ),
    ] {
        let problem = resolve_patch(sent, None).unwrap_err();

        assert_eq!(
            problem.detail.as_deref(),
            Some(format!("{field} must not be blank.").as_str())
        );
    }
}

#[test]
fn patch_checks_the_initials_again_once_they_are_trimmed() {
    let sent = Sent {
        initials: Some(" 1A".to_owned()),
        ..Sent::default()
    };

    let problem = resolve_patch(sent, None).unwrap_err();

    assert_eq!(problem.status, StatusCode::UNPROCESSABLE_ENTITY.as_u16());
}

#[test]
fn the_debug_forms_print_no_secret() {
    let field = Field::Value("Passw0rd1".to_owned());
    let text = format!("{:?} {:?} {field:?}", full(), resolve(full()));

    assert!(!text.contains("Passw0rd"));
    assert!(!text.contains("123456"));
}

#[test]
fn a_field_knows_absent_null_and_a_value_and_prints_no_text() {
    let fields: [Field; 3] = serde_json::from_str(r#"[null, "x", null]"#).unwrap();

    assert!(fields[0].is_null());
    assert_eq!(fields[1].value().as_deref(), Some("x"));
    assert_eq!(Field::Absent.value(), None);
    assert!(!Field::Absent.is_null());
    assert_eq!(
        format!("{:?} {:?} {:?}", Field::Absent, fields[0], fields[1]),
        "Absent Null Value(..)"
    );
}

#[test]
fn the_longest_old_password_new_password_and_code_pass() {
    let sent = Sent {
        old_password: Some("x".repeat(255)),
        new_password: Some(format!("A1{}", "a".repeat(62))),
        two_factor_code: Some("1".repeat(32)),
        ..full()
    };

    for mode in [Mode::Replace, Mode::Patch, Mode::Mutation] {
        assert!(check(mode, &sent, false).is_ok(), "{mode:?}");
    }
}
