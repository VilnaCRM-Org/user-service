//! A request whose body arrives after the account was taken back. The session is checked when the
//! head arrives, so a password reset that commits while the body is on its way ends the session
//! after that check: the handler reads the account first and then requires the session of the
//! caller to be active, and writes nothing.

use std::time::SystemTime;

use serde_json::{Value, json};
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::passkey::PasskeyCredential;
use user_domain::user::UserRepository as _;
use user_infrastructure::persistence::{PgPasskeyCredentials, PgUserRepository};

use crate::account_write_races::{
    Owner, authorized, count, id_of, owner, passkey_record, set_up_second_factor,
};
use crate::authenticator::Authenticator;
use crate::in_process::{Call, Reply, Stack};
use crate::support::database_url;

/// A signed-in account and the service that holds it.
struct Scene {
    pool: PgPool,
    stack: Stack,
    owner: Owner,
    id: String,
}

impl Scene {
    async fn new(pool: PgPool) -> Self {
        let stack = Stack::new(&database_url(&pool).await);
        let owner = owner(&stack, &pool, "held@example.com").await;
        let id = id_of(&pool, &owner).await;
        Self {
            pool,
            stack,
            owner,
            id,
        }
    }

    /// Turns the second factor on and returns the recovery codes.
    async fn with_second_factor(&self) -> Value {
        let code = set_up_second_factor(&self.stack, &self.owner).await;
        let body = json!({"twoFactorCode": code});
        let confirmed = authorized(&self.stack, &self.owner, "/api/2fa/confirm", body).await;
        assert_eq!(confirmed.status, 200, "{}", confirmed.body);
        confirmed.json()["recovery_codes"].clone()
    }

    async fn with_passkey(&self) {
        let credential = PasskeyCredential::register(
            "passkey-1".to_owned(),
            self.id.clone(),
            passkey_record(1),
            "Phone",
            SystemTime::UNIX_EPOCH,
        );
        let passkeys = PgPasskeyCredentials::new(self.pool.clone());
        assert!(passkeys.save(&credential).await.unwrap());
    }

    /// Everything that the requests of this file could write.
    async fn stored(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT u::text FROM users u \
             UNION ALL SELECT p::text FROM passkey_credentials p \
             UNION ALL SELECT c::text FROM passkey_challenges c \
             UNION ALL SELECT r::text FROM recovery_codes r \
             UNION ALL SELECT s::text FROM social_identities s \
             UNION ALL SELECT a::text FROM auth_sessions a \
             UNION ALL SELECT o::text FROM outbox_messages o ORDER BY 1",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// Confirms a password reset of the account, which ends its sessions.
    async fn reset(&self) {
        let owner = PgUserRepository::new(self.pool.clone())
            .find_by_id(&self.id)
            .await
            .unwrap()
            .unwrap();
        crate::oauth_overlap::reset_password(&self.pool, &owner, Vec::new()).await;
    }

    /// Sends `content`, holds it back until the reset has committed, and expects `refusal` and
    /// nothing written.
    async fn refused(&self, (method, path): (&str, &str), content: (&str, Vec<u8>), refusal: &str) {
        let mut before = Vec::new();
        let call = Call {
            method,
            path,
            bearer: Some(&self.owner.token),
            body: None,
        };

        let reply: Reply = self
            .stack
            .send_held(call, content, async {
                self.reset().await;
                before = self.stored().await;
            })
            .await;

        assert!(
            reply.body.contains(refusal),
            "{}: {}",
            reply.status,
            reply.body
        );
        assert_eq!(self.stored().await, before);
    }

    async fn refused_json(&self, route: (&str, &str), body: Value, refusal: &str) {
        let content = body.to_string().into_bytes();
        self.refused(route, ("application/json", content), refusal)
            .await;
    }

    fn user_path(&self) -> String {
        format!("/api/users/{}", self.id)
    }
}

const SIGN_IN: &str = "Authentication required.";
const SIGN_IN_AGAIN: &str = "Re-authentication required.";

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_sign_out_of_every_session_is_refused(pool: PgPool) {
    let scene = Scene::new(pool).await;

    scene
        .refused_json(("POST", "/api/signout/all"), json!({}), SIGN_IN)
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_request_for_passkey_options_stores_no_challenge(pool: PgPool) {
    let scene = Scene::new(pool).await;

    scene
        .refused_json(
            ("POST", "/api/passkeys/register/options"),
            json!({}),
            SIGN_IN_AGAIN,
        )
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_passkey_registration_stores_no_passkey(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let path = "/api/passkeys/register/options";
    let options = authorized(&scene.stack, &scene.owner, path, json!({})).await;
    assert_eq!(options.status, 200, "{}", options.body);
    let options = options.json();
    let body = json!({
        "challengeId": options["challenge_id"],
        "credential": Authenticator::new().create(&options["public_key"]),
        "label": "Software authenticator",
    });

    scene
        .refused_json(("POST", "/api/passkeys/register/complete"), body, SIGN_IN)
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_confirmation_does_not_turn_the_second_factor_on(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let code = set_up_second_factor(&scene.stack, &scene.owner).await;

    scene
        .refused_json(
            ("POST", "/api/2fa/confirm"),
            json!({"twoFactorCode": code}),
            SIGN_IN,
        )
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_request_does_not_turn_the_second_factor_off(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let codes = scene.with_second_factor().await;
    let body = json!({"twoFactorCode": codes[0]});

    scene
        .refused_json(("POST", "/api/2fa/disable"), body, SIGN_IN)
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_regeneration_replaces_no_recovery_code(pool: PgPool) {
    let scene = Scene::new(pool).await;
    scene.with_second_factor().await;

    scene
        .refused_json(
            ("POST", "/api/2fa/recovery-codes"),
            json!({}),
            SIGN_IN_AGAIN,
        )
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_setup_stores_no_secret(pool: PgPool) {
    let scene = Scene::new(pool).await;

    scene
        .refused_json(("POST", "/api/2fa/setup"), json!({}), SIGN_IN_AGAIN)
        .await;
}

/// `PATCH /api/users/{id}`, which changes what `change` names.
async fn a_held_patch(scene: &Scene, change: Value) {
    let content = (
        "application/merge-patch+json",
        change.to_string().into_bytes(),
    );
    scene
        .refused(("PATCH", &scene.user_path()), content, SIGN_IN_AGAIN)
        .await;
}

/// With a second factor no password is owed for a change of the address.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_email_change_is_not_requested(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let codes = scene.with_second_factor().await;

    let change = json!({"email": "elsewhere@example.com", "twoFactorCode": codes[0]});

    a_held_patch(&scene, change).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_change_of_the_initials_is_not_stored(pool: PgPool) {
    let scene = Scene::new(pool).await;

    a_held_patch(&scene, json!({"initials": "ZZ"})).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_removal_leaves_the_passkey(pool: PgPool) {
    let scene = Scene::new(pool).await;
    scene.with_passkey().await;

    scene
        .refused_json(
            ("DELETE", "/api/passkeys/passkey-1"),
            json!({}),
            SIGN_IN_AGAIN,
        )
        .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_deletion_leaves_the_account(pool: PgPool) {
    let scene = Scene::new(pool).await;

    scene
        .refused_json(("DELETE", &scene.user_path()), json!({}), SIGN_IN_AGAIN)
        .await;
    assert_eq!(count(&scene.pool, "SELECT count(*) FROM users").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_held_upload_stores_no_avatar(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let image = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/e2e/fixtures/avatar/photo.png"
    ))
    .unwrap();
    let mut body = b"--held\r\nContent-Disposition: form-data; name=\"avatar\"; \
                     filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
        .to_vec();
    body.extend(image);
    body.extend_from_slice(b"\r\n--held--\r\n");
    let path = format!("{}/avatar", scene.user_path());

    scene
        .refused(
            ("POST", &path),
            ("multipart/form-data; boundary=held", body),
            SIGN_IN,
        )
        .await;
}
