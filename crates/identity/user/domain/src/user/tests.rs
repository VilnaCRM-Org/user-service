use std::any::Any;
use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::{AggregateRoot as _, Uuid};

use super::{
    AvatarKey, EmailChangeRequested, EmailChanged, EventContext, Initials, PasswordAlreadySet,
    PasswordChanged, User, UserConfirmed, UserDeleted, UserRecord, UserRegistered, UserUpdated,
};

fn id(value: u128) -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(value))
}

fn context() -> EventContext {
    EventContext {
        event_id: id(100),
        occurred_at: SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(7))
            .unwrap(),
    }
}

fn initials(value: &str) -> Initials {
    Initials::parse(value).unwrap()
}

fn key(character: char) -> AvatarKey {
    AvatarKey::parse(&format!("{}.webp", character.to_string().repeat(32))).unwrap()
}

fn record() -> UserRecord {
    UserRecord {
        id: id(1),
        email: "Old@Example.com".to_owned(),
        initials: "OL".to_owned(),
        password_hash: "hash".to_owned(),
        confirmed: false,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: Some(true),
        pending_email: None,
        avatar_key: None,
    }
}

fn user() -> User {
    User::restore(record())
}

fn kinds(user: &mut User) -> Vec<&'static str> {
    user.pull_domain_events()
        .iter()
        .map(|event| event.event_type())
        .collect()
}

fn the_only_event<T: Any + Clone>(user: &mut User) -> T {
    let mut events = user.pull_domain_events();
    assert_eq!(events.len(), 1);
    let event: &dyn Any = &*events.remove(0);
    event.downcast_ref::<T>().unwrap().clone()
}

#[test]
fn registering_creates_an_unconfirmed_account_and_records_user_registered() {
    let mut user = User::register(
        id(1),
        "New@Example.com",
        &initials("NU"),
        "hash".to_owned(),
        context(),
    );

    assert_eq!(user.id(), id(1));
    assert_eq!(user.email(), "New@Example.com");
    assert_eq!(user.normalized_email(), "new@example.com");
    assert_eq!(user.initials(), "NU");
    assert_eq!(user.password_hash(), "hash");
    assert!(!user.is_confirmed());
    assert!(!user.is_two_factor_enabled());
    assert!(user.has_password());
    assert!(user.is_password_known());
    assert_eq!(user.pending_email(), None);
    assert_eq!(user.avatar_key(), None);
    assert_eq!(
        the_only_event::<UserRegistered>(&mut user),
        UserRegistered {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            email: "New@Example.com".to_owned(),
        }
    );
}

#[test]
fn restoring_records_no_event_and_keeps_the_state() {
    let mut user = user();

    assert!(user.pull_domain_events().is_empty());
    assert_eq!(user.record(), &record());
    assert_eq!(user.normalized_email(), "old@example.com");
}

#[test]
fn the_debug_output_leaks_neither_the_hash_nor_the_secret() {
    let mut state = record();
    state.two_factor_secret = Some("secret-value".to_owned());
    let user = User::restore(state);

    let shown = format!("{user:?} {:?}", user.record());

    assert!(!shown.contains("hash"));
    assert!(!shown.contains("secret-value"));
    assert!(shown.contains("User"));
}

#[rstest]
#[case::padded("  Old@Example.com\t", "old@example.com")]
#[case::php_trim_characters("\0\u{0B}\r\nOLD@example.COM \0", "old@example.com")]
#[case::unicode_case("ÄÖ@Example.com", "äö@example.com")]
#[case::non_php_whitespace_stays("\u{00A0}a@b.co", "\u{00A0}a@b.co")]
fn normalises_the_address_like_php_trim_and_lower_case(
    #[case] email: &str,
    #[case] expected: &str,
) {
    let mut state = record();
    state.email = email.to_owned();

    assert_eq!(User::restore(state).normalized_email(), expected);
}

#[rstest]
#[case::another_address("new@example.com", true)]
#[case::same_address("old@example.com", false)]
#[case::same_in_another_case("  OLD@EXAMPLE.COM ", false)]
fn detects_an_email_change_on_the_live_address(#[case] candidate: &str, #[case] expected: bool) {
    assert_eq!(user().is_email_change(candidate), expected);
}

#[test]
fn an_unknown_password_state_reads_as_a_password_but_is_not_known() {
    let mut state = record();
    state.has_password = None;
    let user = User::restore(state);

    assert!(user.has_password());
    assert!(!user.is_password_known());
}

#[test]
fn marking_the_password_unknown_clears_both_reads() {
    let mut user = user();

    user.mark_password_unknown();

    assert!(!user.has_password());
    assert!(!user.is_password_known());
}

#[test]
fn setting_a_hash_marks_the_password_known_without_an_event() {
    let mut user = user();
    user.mark_password_unknown();

    user.set_password_hash("new".to_owned());

    assert_eq!(user.password_hash(), "new");
    assert!(user.is_password_known());
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn upgrading_the_hash_keeps_the_password_state() {
    let mut state = record();
    state.has_password = None;
    let mut user = User::restore(state);

    user.upgrade_password_hash("upgraded".to_owned());

    assert_eq!(user.password_hash(), "upgraded");
    assert!(!user.is_password_known());
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn confirming_records_user_confirmed_with_the_token() {
    let mut user = user();

    user.confirm("token-1", context());

    assert!(user.is_confirmed());
    assert_eq!(
        the_only_event::<UserConfirmed>(&mut user),
        UserConfirmed {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            token_value: "token-1".to_owned(),
        }
    );
}

#[test]
fn an_email_change_keeps_the_email_sets_the_pending_one_and_records_the_request() {
    let mut user = user();

    user.update("New@Example.com", Some(&initials("OL")), None, context());

    assert_eq!(user.email(), "Old@Example.com");
    assert_eq!(user.normalized_email(), "old@example.com");
    assert_eq!(user.pending_email(), Some("New@Example.com"));
    assert!(user.has_password());
    assert_eq!(
        the_only_event::<EmailChangeRequested>(&mut user),
        EmailChangeRequested {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            old_email: "Old@Example.com".to_owned(),
            new_email: "New@Example.com".to_owned(),
        }
    );
}

#[test]
fn an_update_without_initials_keeps_the_stored_ones() {
    let mut user = user();

    user.update("old@example.com", None, None, context());

    assert_eq!(user.initials(), "OL");
}

#[test]
fn submitting_the_current_address_withdraws_a_pending_change() {
    let mut state = record();
    state.pending_email = Some("pending@example.com".to_owned());
    let mut user = User::restore(state);

    user.update("old@example.com", Some(&initials("NI")), None, context());

    assert_eq!(user.pending_email(), None);
    assert_eq!(user.initials(), "NI");
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn a_password_change_stores_the_hash_and_records_the_event_after_the_email_request() {
    let mut user = user();
    user.mark_password_unknown();

    user.update(
        "new@example.com",
        Some(&initials("OL")),
        Some("new-hash".to_owned()),
        context(),
    );

    assert_eq!(user.password_hash(), "new-hash");
    assert!(user.is_password_known());
    assert_eq!(
        kinds(&mut user),
        ["email.change_requested", "password.changed"]
    );
}

#[test]
fn a_password_change_event_names_the_account() {
    let mut user = user();

    user.update(
        "old@example.com",
        Some(&initials("OL")),
        Some("x".to_owned()),
        context(),
    );

    assert_eq!(
        the_only_event::<PasswordChanged>(&mut user),
        PasswordChanged {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            email: "Old@Example.com".to_owned(),
        }
    );
}

#[test]
fn user_updated_is_recorded_on_request_with_the_current_address() {
    let mut user = user();

    user.record_user_updated(Some("prev@example.com".to_owned()), true, context());

    assert_eq!(
        the_only_event::<UserUpdated>(&mut user),
        UserUpdated {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            email: "Old@Example.com".to_owned(),
            previous_email: Some("prev@example.com".to_owned()),
            full_name_changed: true,
        }
    );
}

#[test]
fn an_initial_password_is_set_once() {
    let mut user = user();
    user.mark_password_unknown();

    user.set_initial_password("first".to_owned(), context())
        .unwrap();

    assert_eq!(user.password_hash(), "first");
    assert!(user.is_password_known());
    assert_eq!(kinds(&mut user), ["password.changed"]);
    assert_eq!(
        user.set_initial_password("second".to_owned(), context()),
        Err(PasswordAlreadySet)
    );
    assert_eq!(user.password_hash(), "first");
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn an_unknown_password_state_counts_as_already_set() {
    let mut state = record();
    state.has_password = None;
    let mut user = User::restore(state);

    assert_eq!(
        user.set_initial_password("x".to_owned(), context()),
        Err(PasswordAlreadySet)
    );
}

#[test]
fn completing_an_email_change_switches_the_address_and_records_the_event() {
    let mut state = record();
    state.pending_email = Some("New@Example.com".to_owned());
    let mut user = User::restore(state);

    user.complete_email_change("New@Example.com", context());

    assert_eq!(user.email(), "New@Example.com");
    assert_eq!(user.normalized_email(), "new@example.com");
    assert!(user.is_confirmed());
    assert_eq!(user.pending_email(), None);
    assert_eq!(
        the_only_event::<EmailChanged>(&mut user),
        EmailChanged {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            new_email: "New@Example.com".to_owned(),
            old_email: "Old@Example.com".to_owned(),
        }
    );
}

#[test]
fn cancelling_an_email_change_clears_the_pending_address() {
    let mut state = record();
    state.pending_email = Some("new@example.com".to_owned());
    let mut user = User::restore(state);

    user.cancel_email_change();

    assert_eq!(user.pending_email(), None);
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn deleting_records_user_deleted() {
    let mut user = user();

    user.delete(context());

    assert_eq!(
        the_only_event::<UserDeleted>(&mut user),
        UserDeleted {
            event_id: id(100),
            occurred_at: context().occurred_at,
            user_id: id(1),
            email: "Old@Example.com".to_owned(),
        }
    );
}

#[test]
fn pulling_clears_the_recorded_events() {
    let mut user = user();
    user.confirm("t", context());
    user.delete(context());

    assert_eq!(kinds(&mut user), ["user.confirmed", "user.deleted"]);
    assert!(user.pull_domain_events().is_empty());
}

#[test]
fn setting_the_avatar_returns_the_previous_key() {
    let mut user = user();

    assert_eq!(user.set_avatar(Some(key('a'))), None);
    assert_eq!(user.avatar_key(), Some(&key('a')));
    assert_eq!(user.set_avatar(Some(key('b'))), Some(key('a')));
    assert_eq!(user.set_avatar(None), Some(key('b')));
    assert_eq!(user.avatar_key(), None);
}

#[test]
fn two_factor_can_be_enabled_and_disabled_with_its_state() {
    let mut user = user();
    user.set_two_factor_secret(Some("encrypted".to_owned()));
    user.enable_two_factor(context());
    user.record_accepted_totp_timestep(10);

    assert!(user.is_two_factor_enabled());
    assert_eq!(user.two_factor_secret(), Some("encrypted"));
    assert_eq!(user.last_accepted_totp_timestep(), Some(10));

    user.disable_two_factor(context());

    assert!(!user.is_two_factor_enabled());
    assert_eq!(user.two_factor_secret(), None);
    assert_eq!(user.last_accepted_totp_timestep(), None);
}

#[test]
fn turning_two_factor_on_and_off_records_its_events() {
    let mut user = user();
    user.enable_two_factor(context());
    user.disable_two_factor(context());

    let kinds: Vec<&str> = user
        .pull_domain_events()
        .iter()
        .map(|event| event.event_type())
        .collect();

    assert_eq!(
        kinds,
        vec!["user.two_factor_enabled", "user.two_factor_disabled"]
    );
}

#[rstest]
#[case::nothing_accepted_yet(None, 5, false)]
#[case::older_step(Some(10), 9, true)]
#[case::same_step(Some(10), 10, true)]
#[case::newer_step(Some(10), 11, false)]
fn detects_a_replayed_totp_step(
    #[case] last: Option<i64>,
    #[case] candidate: i64,
    #[case] replay: bool,
) {
    let mut state = record();
    state.last_accepted_totp_timestep = last;

    assert_eq!(
        User::restore(state).is_totp_timestep_replay(candidate),
        replay
    );
}

#[test]
fn the_debug_output_names_the_id_and_hides_the_rest() {
    let mut state = record();
    state.two_factor_secret = Some("secret-value".to_owned());
    let expected_id = format!("{:?}", state.id);

    let of_record = format!("{state:?}");
    let of_user = format!("{:?}", User::restore(state));

    assert_eq!(of_record, format!("UserRecord {{ id: {expected_id}, .. }}"));
    assert_eq!(of_user, format!("User {{ id: {expected_id}, .. }}"));
}
