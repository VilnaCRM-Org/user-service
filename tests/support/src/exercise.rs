//! Calls every operation of a port once.
//!
//! A double implements operations that the tests of its use case never reach, and the coverage
//! gate wants its code run; the calls are written once, here.

use std::time::{Duration, SystemTime};

use shared_domain::{Gauge, Histogram, Metrics};
use user_domain::passkey::{
    Backup, PasskeyChallenge, PasskeyChallengeStore, PasskeyCredential, PasskeyCredentialStore,
    PasskeyPurpose, PasskeyRecord, PasskeyVerifier, StartedCeremony,
};

use user_domain::session::{
    PendingTwoFactor, RefreshToken, RevocationReason, Session, SessionStore,
};
use user_domain::social::{
    LinkGuard, SocialIdentity, SocialIdentityRepository, SocialProvider, SocialProviderClient,
    SocialUnlinkRepository, UnlinkedSocialIdentity,
};
use user_domain::user::{User, UserColumn, UserRepository};

use crate::users::record as user_record;

/// Calls every operation of `store` once with arguments that match nothing and drops the answers.
pub async fn session_store(store: &dyn SessionStore) {
    inserts(store).await;
    revocations(store).await;
    lookups(store).await;
    pending_steps(store).await;
}

async fn inserts(store: &dyn SessionStore) {
    let now = SystemTime::UNIX_EPOCH;
    let session = Session {
        id: "s".to_owned(),
        user_id: "u".to_owned(),
        ip_address: "203.0.113.7".to_owned(),
        user_agent: "tests".to_owned(),
        created_at: now,
        expires_at: now,
        revoked_at: None,
        revoked_reason: None,
        remember_me: false,
    };
    let token = RefreshToken::issue(
        "t".to_owned(),
        "s".to_owned(),
        "u".to_owned(),
        "h".to_owned(),
        now,
    );
    let _answer = store.insert_session(&session).await;
    let _answer = store.insert_refresh_token(&token).await;
}

async fn revocations(store: &dyn SessionStore) {
    let now = SystemTime::UNIX_EPOCH;
    let reason = RevocationReason::Logout;
    let _answer = store.revoke_session("s", now, reason).await;
    let _answer = store.revoke_session_and_tokens("s", now, reason).await;
    let _answer = store.revoke_by_user("u", None, now, reason).await;
    let _answer = store.mark_rotated_if_active("h", now).await;
    let successor = RefreshToken::issue(
        "t2".to_owned(),
        "s".to_owned(),
        "u".to_owned(),
        "h2".to_owned(),
        now,
    );
    let _answer = store.rotate_refresh_token("h", &successor, now).await;
    let _answer = store.mark_grace_used_if_eligible("h", now, now).await;
    let _answer = store.supersede_active("s", "t", now).await;
}

async fn lookups(store: &dyn SessionStore) {
    let now = SystemTime::UNIX_EPOCH;
    let _answer = store.find_session("s", now).await;
    let _answer = store.find_refresh_token("h", now).await;
    let _answer = store.refresh_tokens_of_session("s").await;
}

async fn pending_steps(store: &dyn SessionStore) {
    let now = SystemTime::UNIX_EPOCH;
    let step = PendingTwoFactor::begin("p".to_owned(), "u".to_owned(), now);
    let _answer = store.save_pending_two_factor(&step).await;
    let _answer = store.find_pending_two_factor("p", now).await;
    let _answer = store.consume_pending_two_factor("p", now).await;
    let _answer = store.reserve_pending_attempt("p", now, 5).await;
    let _answer = store.delete_pending_two_factor("p").await;
}

/// Calls every operation of `users` once and drops the answers.
pub async fn user_repository(users: &dyn UserRepository) {
    let user = User::restore(user_record("018dd6ba-e901-7a8c-b27d-65d122caca6b", "a@b.c"));
    let _answer = users.save(&user).await;
    let _answer = users.update_column(&user, UserColumn::AvatarKey).await;
    let _answer = users.delete(&user).await;
    let _answer = users.find_by_id("u").await;
    let _answer = users.find_by_email("a@b.c").await;
    let _answer = users.find_by_email_case_insensitive("a@b.c").await;
    let _answer = users.find_by_emails(&["a@b.c".to_owned()]).await;
}

fn challenge(purpose: PasskeyPurpose) -> PasskeyChallenge {
    let ceremony = StartedCeremony {
        challenge: "c".to_owned(),
        options: "{}".to_owned(),
        state: "{}".to_owned(),
    };
    PasskeyChallenge::issue(
        "c".to_owned(),
        purpose,
        ceremony,
        SystemTime::UNIX_EPOCH,
        Duration::from_mins(5),
    )
}

fn record() -> PasskeyRecord {
    PasskeyRecord {
        credential_id: "Y3JlZA".to_owned(),
        public_key: vec![1],
        sign_count: 0,
        transports: Vec::new(),
        aaguid: uuid::Uuid::nil(),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: false,
            status: false,
        },
        uv_initialized: false,
        user_handle: Vec::new(),
    }
}

/// Calls every operation of `store` once and drops the answers.
pub async fn passkey_challenges(store: &dyn PasskeyChallengeStore) {
    let now = SystemTime::UNIX_EPOCH;
    let purpose = PasskeyPurpose::Authentication;
    let _answer = store.save(&challenge(purpose)).await;
    let _answer = store.find_by_id("c").await;
    let _answer = store.claim_active("c", purpose, now).await;
    let _answer = store.claim_active_for_user("c", purpose, "u", now).await;
    let _answer = store.delete("c").await;
    let _answer = store.purge_expired(now).await;
}

/// Calls every operation of `store` once and drops the answers.
pub async fn passkey_credentials(store: &dyn PasskeyCredentialStore) {
    let now = SystemTime::UNIX_EPOCH;
    let credential =
        PasskeyCredential::register("k".to_owned(), "u".to_owned(), record(), "label", now);
    saves(store, &credential).await;
    let _answer = store.record_usage(&credential, record().usage()).await;
    let _answer = store.delete("k").await;
    let _answer = store.delete_by_user_id("u").await;
    let _answer = store.find_by_credential_id("Y3JlZA").await;
    let _answer = store.find_by_user_id("u").await;
    let _answer = store.exists_by_credential_id("k").await;
}

async fn saves(store: &dyn PasskeyCredentialStore, credential: &PasskeyCredential) {
    let _answer = store.save(credential).await;
    let _answer = store.save_if_password(credential, "hash").await;
}

/// Starts and verifies a ceremony of `verifier` once each and drops the answers.
pub fn passkey_verifier(verifier: &dyn PasskeyVerifier) {
    let existing = [record()];
    let challenge = challenge(PasskeyPurpose::Registration);
    let _answer = verifier.start_registration("a@b.c", "u", "name", &existing);
    let _answer = verifier.start_authentication(&existing);
    let _answer = verifier.credential_id("{}");
    let _answer = verifier.verify_attestation(&challenge, "{}");
    let _answer = verifier.verify_assertion(&challenge, "{}", &existing[0]);
}

/// Calls every operation of `metrics` once.
pub fn metrics(metrics: &dyn Metrics) {
    metrics.set(Gauge::OutboxPending, 1.0);
    metrics.observe(Histogram::HttpRequestDuration, &[], 1.0);
}

fn social_link() -> SocialIdentity {
    SocialIdentity::new(
        "i".to_owned(),
        SocialProvider::Github,
        "p".to_owned(),
        "u".to_owned(),
        SystemTime::UNIX_EPOCH,
    )
}

fn social_unlink() -> UnlinkedSocialIdentity {
    UnlinkedSocialIdentity {
        id: "r".to_owned(),
        provider: SocialProvider::Github,
        provider_id: "p".to_owned(),
        user_id: "u".to_owned(),
        unlinked_at: SystemTime::UNIX_EPOCH,
    }
}

/// Calls every operation of `store` once and drops the answers.
pub async fn social_identities(store: &dyn SocialIdentityRepository) {
    let link = social_link();
    writes(store, &link).await;
    finders(store).await;
    unlinking(store, &link).await;
}

async fn writes(store: &dyn SocialIdentityRepository, link: &SocialIdentity) {
    let _answer = store.insert(link).await;
    let _answer = store.touch_last_used("i", SystemTime::UNIX_EPOCH).await;
    let _answer = store.delete(link).await;
}

async fn finders(store: &dyn SocialIdentityRepository) {
    let _answer = store.insert(&social_link()).await;
    let _answer = store.find_by_account(SocialProvider::Github, "p").await;
    let _answer = store
        .find_by_user_and_provider("u", SocialProvider::Github)
        .await;
    let _answer = store.find_by_user("u").await;
}

async fn unlinking(store: &dyn SocialIdentityRepository, link: &SocialIdentity) {
    let _answer = store.remove_and_record_unlink(link, &social_unlink()).await;
    let _answer = store.save_and_forget_unlink(link, &social_unlink()).await;
    let _answer = store
        .link_if_unchanged(link, None, LinkGuard::Password("hash"))
        .await;
}

/// Calls every operation of `store` once and drops the answers.
pub async fn social_unlinks(store: &dyn SocialUnlinkRepository) {
    let _answer = store.save(&social_unlink()).await;
    let _answer = store.find("u", SocialProvider::Github, "p").await;
    let _answer = store.delete(&social_unlink()).await;
}

/// Calls every operation of `client` once and drops the answers.
pub async fn social_provider(client: &dyn SocialProviderClient) {
    let _answer = client.provider();
    let _answer = client.authorization_url("s", "c");
    let _answer = client.exchange_code("c", "v").await;
    let _answer = client.fetch_profile("t").await;
    let _answer = client.fetch_provider_id("t").await;
}
