use rstest::rstest;
use shared_domain::Uuid;
use user_domain::user::{AvatarKey, User, UserRecord};

use super::CachedUser;

fn record() -> UserRecord {
    UserRecord {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(5)),
        email: "Ann@Example.com".to_owned(),
        initials: "AB".to_owned(),
        password_hash: "$2y$12$hash".to_owned(),
        confirmed: true,
        two_factor_enabled: true,
        two_factor_secret: Some("secret".to_owned()),
        last_accepted_totp_timestep: Some(123),
        has_password: Some(false),
        pending_email: Some("new@example.com".to_owned()),
        avatar_key: Some(AvatarKey::parse(&format!("{}.webp", "a".repeat(32))).unwrap()),
    }
}

fn bare() -> UserRecord {
    UserRecord {
        confirmed: false,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: None,
        pending_email: None,
        avatar_key: None,
        ..record()
    }
}

#[rstest]
#[case::every_field(record())]
#[case::no_optional_field(bare())]
fn a_user_reads_back_without_its_credentials(#[case] record: UserRecord) {
    let text = CachedUser::encode(&User::restore(record.clone()));

    let user = CachedUser::decode(&text).unwrap();

    assert_eq!(
        user.record(),
        &UserRecord {
            password_hash: String::new(),
            two_factor_secret: None,
            last_accepted_totp_timestep: None,
            ..record
        }
    );
}

#[test]
fn the_text_holds_no_credential_field() {
    let text = CachedUser::encode(&User::restore(record()));

    assert!(text.contains(r#""id":"00000000-0000-0000-0000-000000000005""#));
    for forbidden in [
        "password_hash",
        "$2y$12$hash",
        "two_factor_secret",
        "secret",
        "last_accepted_totp_timestep",
        "123",
    ] {
        assert!(!text.contains(forbidden), "{forbidden} is in {text}");
    }
}

#[test]
fn an_entry_that_carries_a_credential_field_is_not_one() {
    let text = r#"{"id":"00000000-0000-0000-0000-000000000005","email":"e","initials":"i","password_hash":"$2y$12$forged","confirmed":false,"two_factor_enabled":false,"has_password":null,"pending_email":null,"avatar_key":null}"#;

    assert!(CachedUser::decode(text).is_none());
}

#[rstest]
#[case::not_json("not json")]
#[case::empty("")]
#[case::missing_fields(r#"{"id":"00000000-0000-0000-0000-000000000005"}"#)]
#[case::bad_id(
    r#"{"id":"x","email":"e","initials":"i","confirmed":false,"two_factor_enabled":false,"has_password":null,"pending_email":null,"avatar_key":null}"#
)]
#[case::bad_avatar_key(
    r#"{"id":"00000000-0000-0000-0000-000000000005","email":"e","initials":"i","confirmed":false,"two_factor_enabled":false,"has_password":null,"pending_email":null,"avatar_key":"x.png"}"#
)]
fn text_that_is_not_a_cached_user_reads_as_nothing(#[case] text: &str) {
    assert!(CachedUser::decode(text).is_none());
}
