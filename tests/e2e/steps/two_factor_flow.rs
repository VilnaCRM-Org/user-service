//! Steps of `two_factor_auth.feature`, in the wording of the PHP `PendingTwoFactorContext`,
//! `TwoFactorRecoveryStateContext`, `TwoFactorRecoveryResponseContext`, `TwoFactorManagementRequestContext`
//! and `ScenarioStorageContext`: the pending sessions, the recovery codes of a user and the answers of the
//! setup, the confirmation, the disabling and the regeneration.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then};
use serde_json::{Value, json};
use shared_domain::Clock as _;
use shared_domain::port::kv::KeyValueStore;
use time::OffsetDateTime;
use user_domain::credential::RecoveryCodeHasher as _;
use user_domain::lockout::second_factor::{SecondFactorGuard as _, SecondFactorPolicy};
use user_domain::user::normalize_email;
use user_infrastructure::crypto::Argon2RecoveryCodeHasher;
use user_infrastructure::lockout::second_factor::KeyValueSecondFactorGuard;

use crate::steps::auth_gate::SECRET;
use crate::steps::sign_in::{DEFAULT_TOTP_SECRET, TIMING_SAMPLES, totp_code};
use crate::world::AppWorld;

/// Where `input.rs` remembers the e-mail address of the account whose recovery codes it created.
const CODES_KEY: &str = "recovery_codes";
/// The recovery code of the accounts that `profile.rs` creates.
const SINGLE_CODE: &str = "ABCD-EFGH";
/// Where the plain recovery codes of a user are remembered between two steps.
const STORED_CODES: &str = "stored_recovery_codes";
/// Where the recovery code that a step sent last is remembered.
const LAST_CODE: &str = "last_recovery_code";
/// Where a recovery code that a step stored for later is remembered.
const STORED_CODE: &str = "stored_recovery_code";
/// The most that a timing of a sign-in step may differ from another, in milliseconds.
const TIMING_FLOOR_MS: f64 = 250.0;
/// The share of a time that its difference to another may be.
const TIMING_SHARE: f64 = 0.7;

/// The id of the account of `email`.
async fn id_of(world: &mut AppWorld, email: &str) -> String {
    sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
        .bind(normalize_email(email))
        .fetch_one(&mut world.connect().await)
        .await
        .unwrap_or_else(|_| panic!("user {email} not found"))
}

/// The e-mail address of the account the scenario is about: the signed-in user, else the one that a step gave
/// recovery codes, else the one that signed in last.
fn scenario_email(world: &AppWorld) -> String {
    world
        .principal()
        .and_then(|principal| principal.email.clone())
        .or_else(|| world.sign_in.texts.get(CODES_KEY).cloned())
        .or_else(|| world.sign_in.email.clone())
        .expect("a step named the user of the scenario")
}

/// The plain recovery code that belongs to the row `row_id` of the account `id`, as the steps that create the
/// codes choose them.
fn plain_code(row_id: &str, id: &str) -> String {
    row_id.strip_prefix(&format!("recovery-{id}-")).map_or_else(
        || SINGLE_CODE.to_owned(),
        |index| format!("abcd-{index:0>4}"),
    )
}

/// The plain codes of the unused rows of the account `email`, the first to be spent first.
async fn unused_codes(world: &mut AppWorld, email: &str) -> Vec<String> {
    let id = id_of(world, email).await;
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM recovery_codes WHERE user_id = $1 AND used_at IS NULL ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&mut world.connect().await)
    .await
    .expect("the codes are readable");
    rows.iter().map(|row| plain_code(row, &id)).collect()
}

/// The recovery code of the account of the scenario that was spent last.
async fn spent_code(world: &mut AppWorld) -> String {
    let email = scenario_email(world);
    let id = id_of(world, &email).await;
    let row: String = sqlx::query_scalar(
        "SELECT id FROM recovery_codes WHERE user_id = $1 AND used_at IS NOT NULL ORDER BY used_at DESC, id LIMIT 1",
    )
    .bind(&id)
    .fetch_one(&mut world.connect().await)
    .await
    .unwrap_or_else(|_| panic!("{email} has spent no recovery code"));
    plain_code(&row, &id)
}

/// An unused recovery code of the account of the scenario.
async fn unused_code(world: &mut AppWorld) -> String {
    let email = scenario_email(world);
    unused_codes(world, &email)
        .await
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no unused recovery code found for {email}"))
}

/// The pending session of the scenario.
fn pending(world: &AppWorld) -> String {
    world
        .sign_in
        .texts
        .get("pending_session_id")
        .cloned()
        .or_else(|| {
            world
                .reply()
                .json()
                .get("pending_session_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .expect("a pending_session_id was stored or answered")
}

fn body_with(world: &mut AppWorld, members: &[(&str, Option<&str>)]) {
    let body: serde_json::Map<String, Value> = members
        .iter()
        .filter_map(|(name, value)| value.map(|value| ((*name).to_owned(), json!(value))))
        .collect();
    world.set_request_body(Value::Object(body).to_string());
}

fn complete_with(world: &mut AppWorld, pending: &str, code: &str) {
    body_with(
        world,
        &[
            ("pendingSessionId", Some(pending)),
            ("twoFactorCode", Some(code)),
        ],
    );
}

/// The secret of the second factor of the scenario: the one of the setup, else the one of the steps.
fn secret(world: &AppWorld) -> String {
    world
        .sign_in
        .texts
        .get(SECRET)
        .cloned()
        .unwrap_or_else(|| DEFAULT_TOTP_SECRET.to_owned())
}

// Pending sessions.

#[given(expr = "an expired pending session exists for user {string}")]
async fn expired_pending_session(world: &mut AppWorld, email: String) {
    let id = id_of(world, &email).await;
    let now = world.fakes().clock.now();
    let created = OffsetDateTime::from(
        now.checked_sub(Duration::from_mins(10))
            .expect("the clock is past the beginning of time"),
    );
    let expired = OffsetDateTime::from(
        now.checked_sub(Duration::from_mins(5))
            .expect("the clock is past the beginning of time"),
    );
    let session = format!("expired-{id}");
    sqlx::query(
        "INSERT INTO pending_two_factor (id, user_id, created_at, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(&session)
    .bind(&id)
    .bind(created)
    .bind(expired)
    .execute(&mut world.connect().await)
    .await
    .expect("the pending session is stored");
    world
        .sign_in
        .texts
        .insert("pending_session_id".to_owned(), session.clone());
    world
        .sign_in
        .texts
        .insert("expired_pending_session_id".to_owned(), session);
}

#[given("completing 2FA with the expired pending_session_id and a valid TOTP code")]
fn complete_with_expired_session(world: &mut AppWorld) {
    let session = world
        .sign_in
        .texts
        .get("expired_pending_session_id")
        .or_else(|| world.sign_in.texts.get("pending_session_id"))
        .cloned()
        .expect("an expired pending session was created");
    let code = totp_code(DEFAULT_TOTP_SECRET, world.now());
    complete_with(world, &session, &code);
}

#[given(expr = "completing 2FA with no pending_session_id and code {string}")]
fn complete_without_session(world: &mut AppWorld, code: String) {
    body_with(world, &[("twoFactorCode", Some(&code))]);
}

#[given(expr = "completing 2FA with pending_session_id {string} and no code")]
fn complete_without_code(world: &mut AppWorld, session: String) {
    body_with(world, &[("pendingSessionId", Some(&session))]);
}

#[given(expr = "I store the pending_session_id from the response as {string}")]
#[then(expr = "I store the pending_session_id from the response as {string}")]
fn store_pending_as(world: &mut AppWorld, key: String) {
    let session = world
        .reply()
        .json()
        .get("pending_session_id")
        .and_then(Value::as_str)
        .expect("the response holds a pending_session_id")
        .to_owned();
    world.sign_in.texts.insert(key, session);
}

#[given(expr = "completing 2FA with stored pending_session_id {string} and a valid TOTP code")]
fn complete_with_named_session(world: &mut AppWorld, key: String) {
    let session = world
        .sign_in
        .texts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| panic!("the stored pending_session_id {key} is missing"));
    let code = totp_code(DEFAULT_TOTP_SECRET, world.now());
    complete_with(world, &session, &code);
}

#[given(expr = "{int} failed 2FA attempts have been recorded for email {string}")]
fn failed_attempts_recorded(world: &mut AppWorld, attempts: u32, email: String) {
    // As in PHP, the step only names the account: the sign-in lockout counts the attempts of a sign-in.
    world.sign_in.texts.insert(
        "failed_two_factor_attempts".to_owned(),
        attempts.to_string(),
    );
    world.sign_in.email = Some(email);
}

#[given(expr = "{int} wrong second-factor codes have been recorded for email {string}")]
async fn wrong_second_factor_codes_recorded(world: &mut AppWorld, count: u32, email: String) {
    let id = id_of(world, &email).await;
    let kv: Arc<dyn KeyValueStore> =
        Arc::<test_support::kv::FakeKeyValueStore>::clone(&world.fakes().kv);
    let guard = KeyValueSecondFactorGuard::new(kv, SecondFactorPolicy::default());
    for _attempt in 0..count {
        guard
            .record_failure(&id)
            .await
            .expect("the wrong code is recorded");
    }
}

// Disabling and confirming.

#[given("disabling 2FA with a valid TOTP code")]
fn disabling_with_valid_code(world: &mut AppWorld) {
    let code = totp_code(&secret(world), world.now());
    body_with(world, &[("twoFactorCode", Some(&code))]);
}

#[given("disabling 2FA with a valid recovery code")]
async fn disabling_with_recovery_code(world: &mut AppWorld) {
    let code = unused_code(world).await;
    world
        .sign_in
        .texts
        .insert(LAST_CODE.to_owned(), code.clone());
    body_with(world, &[("twoFactorCode", Some(&code))]);
}

#[given(expr = "user {string} has not completed 2FA setup")]
async fn has_not_completed_setup(world: &mut AppWorld, email: String) {
    let mut connection = world.connect().await;
    sqlx::query(
        "UPDATE users SET two_factor_enabled = false, two_factor_secret = NULL WHERE normalized_email = $1",
    )
    .bind(normalize_email(&email))
    .execute(&mut connection)
    .await
    .expect("the second factor is switched off");
}

#[then(expr = "user with email {string} should have two-factor enabled")]
async fn user_has_two_factor_enabled(world: &mut AppWorld, email: String) {
    let row: Option<(bool, Option<String>)> = sqlx::query_as(
        "SELECT two_factor_enabled, two_factor_secret FROM users WHERE normalized_email = $1",
    )
    .bind(normalize_email(&email))
    .fetch_optional(&mut world.connect().await)
    .await
    .expect("read the account");
    assert!(
        matches!(row, Some((true, Some(_)))),
        "the account of {email} has two-factor authentication off, no secret, or does not exist"
    );
}

#[then(expr = "all recovery codes for user {string} should be invalidated")]
async fn all_codes_invalidated(world: &mut AppWorld, email: String) {
    let id = id_of(world, &email).await;
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM recovery_codes WHERE user_id = $1")
            .bind(id)
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the codes are countable");
    assert_eq!(remaining, 0, "recovery codes of {email} remain");
}

// The recovery codes of a user.

#[given(expr = "all {int} recovery codes for user {string} have been used")]
async fn all_codes_used(world: &mut AppWorld, count: usize, email: String) {
    let id = id_of(world, &email).await;
    let now = OffsetDateTime::from(world.fakes().clock.now());
    let used = sqlx::query(
        "UPDATE recovery_codes SET used_at = $1 WHERE user_id = $2 AND used_at IS NULL",
    )
    .bind(now)
    .bind(id)
    .execute(&mut world.connect().await)
    .await
    .expect("the codes are marked used")
    .rows_affected();
    assert_eq!(
        usize::try_from(used).expect("a small count"),
        count,
        "the account of {email} did not hold {count} unused codes"
    );
}

fn complete_with_code(world: &mut AppWorld, code: &str) {
    let session = pending(world);
    world
        .sign_in
        .texts
        .insert(LAST_CODE.to_owned(), code.to_owned());
    complete_with(world, &session, code);
}

#[given("completing 2FA with the stored pending_session_id and the last valid recovery code")]
async fn complete_with_last_code(world: &mut AppWorld) {
    let code = unused_code(world).await;
    complete_with_code(world, &code);
}

#[given("completing 2FA with the stored pending_session_id and the same recovery code")]
async fn complete_with_same_code(world: &mut AppWorld) {
    let code = match world.sign_in.texts.get(LAST_CODE).cloned() {
        Some(code) => code,
        None => spent_code(world).await,
    };
    let session = pending(world);
    complete_with(world, &session, &code);
}

#[given("I store a valid recovery code")]
async fn store_valid_code(world: &mut AppWorld) {
    let code = unused_code(world).await;
    world.sign_in.texts.insert(STORED_CODE.to_owned(), code);
}

#[given("I store a valid recovery code in uppercase")]
async fn store_valid_code_in_uppercase(world: &mut AppWorld) {
    let code = unused_code(world).await.to_uppercase();
    world.sign_in.texts.insert(STORED_CODE.to_owned(), code);
}

#[given(
    "completing 2FA with the stored pending_session_id and the previously stored recovery code"
)]
fn complete_with_stored_code(world: &mut AppWorld) {
    let code = world
        .sign_in
        .texts
        .get(STORED_CODE)
        .cloned()
        .expect("a recovery code was stored");
    let session = pending(world);
    complete_with(world, &session, &code);
}

#[given("completing 2FA with the stored pending_session_id and the uppercase recovery code")]
fn complete_with_uppercase_code(world: &mut AppWorld) {
    complete_with_stored_code(world);
}

#[given("I store the current recovery codes")]
#[then("I store the current recovery codes")]
async fn store_current_codes(world: &mut AppWorld) {
    let email = scenario_email(world);
    let codes = unused_codes(world, &email).await;
    assert!(!codes.is_empty(), "{email} holds no recovery codes");
    world
        .sign_in
        .texts
        .insert(STORED_CODES.to_owned(), codes.join(","));
}

/// The recovery codes of the last response.
fn answered_codes(world: &AppWorld) -> Vec<String> {
    world
        .reply()
        .json()
        .get("recovery_codes")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no recovery codes in {}", world.reply().body))
        .iter()
        .map(|code| code.as_str().expect("a recovery code is text").to_owned())
        .collect()
}

#[then("all previous recovery codes should be invalidated")]
async fn previous_codes_invalidated(world: &mut AppWorld) {
    let previous = world
        .sign_in
        .texts
        .get(STORED_CODES)
        .cloned()
        .expect("the recovery codes were stored");
    let email = scenario_email(world);
    let id = id_of(world, &email).await;
    let stored: Vec<String> =
        sqlx::query_scalar("SELECT code_hash FROM recovery_codes WHERE user_id = $1")
            .bind(id)
            .fetch_all(&mut world.connect().await)
            .await
            .expect("the codes are readable");
    let hasher = Argon2RecoveryCodeHasher::new();
    for code in previous.split(',') {
        for hash in &stored {
            assert!(
                !hasher.matches(code, hash).await.expect("the check runs"),
                "the previous code {code} still matches a current code"
            );
        }
    }
}

#[then("the new recovery codes should differ from the stored ones")]
fn new_codes_differ(world: &mut AppWorld) {
    let previous = world
        .sign_in
        .texts
        .get(STORED_CODES)
        .cloned()
        .expect("the recovery codes were stored");
    let current = answered_codes(world);
    for code in previous.split(',') {
        assert!(
            !current.iter().any(|new| new.eq_ignore_ascii_case(code)),
            "the new codes {current:?} hold the stored code {code}"
        );
    }
}

#[then(expr = "all {int} recovery codes should be unique")]
fn codes_are_unique(world: &mut AppWorld, count: usize) {
    let mut codes = answered_codes(world);
    assert_eq!(codes.len(), count);
    codes.sort();
    codes.dedup();
    assert_eq!(codes.len(), count, "the recovery codes repeat");
}

#[then(expr = "each recovery code should match the format {string}")]
fn codes_have_format(world: &mut AppWorld, format: String) {
    assert_eq!(format, "xxxx-xxxx");
    for code in answered_codes(world) {
        assert!(matches(&code, "[A-Za-z0-9]{4}-[A-Za-z0-9]{4}"), "{code}");
    }
}

#[then(expr = "each recovery code should be {int} characters long")]
fn codes_have_length(world: &mut AppWorld, length: usize) {
    for code in answered_codes(world) {
        assert_eq!(code.len(), length, "{code}");
    }
}

#[then(expr = "each recovery code should match pattern {string}")]
fn codes_match_pattern(world: &mut AppWorld, pattern: String) {
    for code in answered_codes(world) {
        assert!(matches(&code, &pattern), "{code} does not match {pattern}");
    }
}

/// The characters of the bracket class `members` (the text between `[` and `]`), with its ranges spelled out.
fn expand_class(members: &str) -> Vec<char> {
    let mut characters = members.chars().peekable();
    let mut class = Vec::new();
    while let Some(first) = characters.next() {
        if characters.next_if_eq(&'-').is_some() {
            match characters.next() {
                Some(last) => class.extend(first..=last),
                None => class.extend([first, '-']),
            }
        } else {
            class.push(first);
        }
    }
    class
}

/// The characters one token of `pattern` accepts, and how many of them it needs: a bracket class with an
/// optional `{n}` count, or one literal character.
fn next_token(tokens: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<(Vec<char>, usize)> {
    let token = tokens.next()?;
    if token != '[' {
        return Some((vec![token], 1));
    }
    let members: String = tokens
        .by_ref()
        .take_while(|member| *member != ']')
        .collect();
    let count = if tokens.next_if_eq(&'{').is_some() {
        let digits: String = tokens.by_ref().take_while(|digit| *digit != '}').collect();
        digits.parse().expect("a count")
    } else {
        1
    };
    Some((expand_class(&members), count))
}

/// Whether the whole of `text` matches `pattern`, a sequence of literals and of bracket classes, each class
/// with an optional `{n}` count: the only patterns the features use.
fn matches(text: &str, pattern: &str) -> bool {
    let mut rest = text;
    let mut tokens = pattern.chars().peekable();
    while let Some((class, count)) = next_token(&mut tokens) {
        for _ in 0..count {
            let mut characters = rest.chars();
            match characters.next() {
                Some(found) if class.contains(&found) => rest = characters.as_str(),
                _ => return false,
            }
        }
    }
    rest.is_empty()
}

// The answers of the setup.

#[then(expr = "the otpauth_uri should contain {string}")]
fn otpauth_uri_contains(world: &mut AppWorld, fragment: String) {
    let uri = world.reply().json()["otpauth_uri"]
        .as_str()
        .expect("the response holds an otpauth_uri")
        .to_owned();
    assert!(uri.contains(&fragment), "{uri} lacks {fragment}");
}

#[given(expr = "I store the setup secret from the response as {string}")]
#[then(expr = "I store the setup secret from the response as {string}")]
fn store_setup_secret(world: &mut AppWorld, key: String) {
    let secret = world.reply().json()["secret"]
        .as_str()
        .expect("the response holds a secret")
        .to_owned();
    world.sign_in.texts.insert(key, secret);
}

#[then(expr = "stored {string} should differ from stored {string}")]
fn stored_values_differ(world: &mut AppWorld, first: String, second: String) {
    let texts = &world.sign_in.texts;
    let first = texts.get(&first).expect("a stored value");
    let second = texts.get(&second).expect("a stored value");
    assert_ne!(first, second);
}

// Timing.

/// The password of the account that the timing scenario signs in with.
const TIMING_PASSWORD: &str = "passWORD1";

/// Signs the account of the scenario in again and answers the id of the new pending session.
///
/// Every timed answer gets a pending session of its own: a pending session allows only
/// `MAX_FAILED_ATTEMPTS` failures, and a valid completion consumes it.
async fn fresh_pending(world: &mut AppWorld) -> String {
    let email = world
        .sign_in
        .email
        .clone()
        .expect("a step named the account that signs in");
    let body = json!({ "email": email, "password": TIMING_PASSWORD });
    world.set_request_body(body.to_string());
    world.send("POST", "/api/signin", None, "").await;
    assert_eq!(world.reply().status, 200, "body: {}", world.reply().body);
    world.reply().json()["pending_session_id"]
        .as_str()
        .expect("the sign-in answers a pending_session_id")
        .to_owned()
}

/// Completes the second factor of a new pending session with `code` and answers the time taken.
async fn timed_completion(world: &mut AppWorld, code: &str, status: u16) -> f64 {
    let session = fresh_pending(world).await;
    complete_with(world, &session, code);
    world.send("POST", "/api/signin/2fa", None, "").await;
    assert_eq!(world.reply().status, status, "body: {}", world.reply().body);
    world.reply().elapsed_ms
}

#[then("the response time should not reveal code validity")]
async fn time_does_not_reveal_validity(world: &mut AppWorld) {
    // A single answer is noisy, so the fastest of several answers of each kind is compared, as the
    // other timing steps do. The invalid answer that the scenario holds is the first sample.
    let mut invalid = world.reply().elapsed_ms;
    for _ in 1..TIMING_SAMPLES {
        invalid = invalid.min(timed_completion(world, "000000", 401).await);
    }
    let mut control = f64::INFINITY;
    for _ in 0..TIMING_SAMPLES {
        // The replay guard refuses a time step that was accepted: each valid code is of a later one.
        world.fakes().clock.advance_minutes(1);
        let code = totp_code(DEFAULT_TOTP_SECRET, world.now());
        control = control.min(timed_completion(world, &code, 200).await);
    }
    let allowed = TIMING_FLOOR_MS
        .max(control * TIMING_SHARE)
        .max(invalid * TIMING_SHARE);
    assert!(
        (invalid - control).abs() <= allowed,
        "the invalid code took {invalid} ms, the valid one {control} ms"
    );
}
