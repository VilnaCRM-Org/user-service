//! Every authentication event reaches the `auth_audit` channel once, with the PHP event name and
//! the allow-listed fields only, over REST and over GraphQL; and no secret reaches any log line.
//!
//! The service runs in the test process over the compose database, with the log format of the
//! binary captured, so the lines are the ones an operator would read.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::LazyLock;

use serde_json::{Value, json};
use shared_domain::port::mail::DeliveryKey;
use shared_domain::{NormalizedEmail, Uuid, UuidGenerator as _};
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::mail::PayloadCipher;
use shared_infrastructure::mail::payload::associated_data;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::telemetry::TracingAuditLog;
use sqlx::{PgPool, Row as _};
use totp_rs::{Builder, Secret};
use user_domain::credential::{PasswordHasher as _, RecoveryCodeHasher as _, SecretCipher as _};
use user_domain::user::normalize_email;
use user_infrastructure::crypto::{AesGcmSecretCipher, Argon2RecoveryCodeHasher};

use crate::in_process::{Reply, Stack, TWO_FACTOR_KEY, audit_lines, capture_logs, captured_text};
use crate::support::database_url;

/// The TOTP secret of the second-factor user.
const TOTP_SECRET: &str = "JBSWY3DPEHPK3PXP";
const RECOVERY_CODE: &str = "ABCD-EFGH";
const PASSWORD: &str = "Quartz-Marble-4471";
const NEW_PASSWORD: &str = "Fresh-Harbor-5530";
/// Made when the test runs, because the code scanning reports every password that is written in the source.
static WRONG_PASSWORD: LazyLock<String> =
    LazyLock::new(|| format!("Wrong-Anvil-{}", std::process::id()));
/// Where the client moves to after its first sign-in.
const MOVED: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 23));

/// What a line of the channel may hold besides the event: the allow-list of the writer and the
/// fields every line of the log format has.
const ALLOWED_FIELDS: [&str; 14] = [
    "timestamp",
    "level",
    "target",
    "channel",
    "event",
    "user_id",
    "account_ref",
    "session_id",
    "client_ip",
    "reason",
    "trace_id",
    "span",
    "spans",
    "message",
];

#[derive(Debug, Clone, Copy)]
enum Wire {
    Rest,
    GraphQl,
}

/// What a call answered, whatever the wire.
#[derive(Debug, Default)]
struct Outcome {
    accepted: bool,
    access_token: Option<String>,
    refresh_token: Option<String>,
    pending_session_id: Option<String>,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn literal(text: &str) -> String {
    Value::from(text).to_string()
}

struct Case {
    stack: Stack,
    wire: Wire,
    /// What the account of each name is known as in the lines: its identifier, or the reference
    /// of an account that does not exist.
    marks: BTreeSet<String>,
    /// Everything that must never be logged.
    secrets: Vec<String>,
}

impl Case {
    fn new(stack: Stack, wire: Wire) -> Self {
        let mut secrets: Vec<String> = [
            PASSWORD,
            WRONG_PASSWORD.as_str(),
            NEW_PASSWORD,
            TOTP_SECRET,
            RECOVERY_CODE,
        ]
        .map(str::to_owned)
        .to_vec();
        secrets.push(TWO_FACTOR_KEY.to_owned());
        Self {
            stack,
            wire,
            marks: BTreeSet::new(),
            secrets,
        }
    }

    fn keep_secret(&mut self, secret: Option<&String>) {
        if let Some(secret) = secret {
            self.secrets.push(secret.clone());
        }
    }

    /// The lines of the channel that are about the accounts of this case.
    fn mine(&self) -> Vec<Value> {
        audit_lines()
            .into_iter()
            .filter(|line| {
                ["user_id", "account_ref"].iter().any(|field| {
                    line[field]
                        .as_str()
                        .is_some_and(|value| self.marks.contains(value))
                })
            })
            .collect()
    }

    fn mark(&self) -> usize {
        self.mine().len()
    }

    /// The events written since `mark`, in order.
    fn events_since(&self, mark: usize) -> Vec<String> {
        self.mine()
            .iter()
            .skip(mark)
            .map(|line| line["event"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The events since `mark` once there are `count` of them, or after 10 s: a reset request is
    /// stored, and audited, after the service answered.
    async fn events_settled(&self, mark: usize, count: usize) -> Vec<String> {
        for _ in 0..200 {
            if self.events_since(mark).len() >= count {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        self.events_since(mark)
    }

    fn account_ref(&mut self, email: &str) -> String {
        let hash = TracingAuditLog::new(self.stack.config.app.secret.expose())
            .account_hash(&NormalizedEmail::parse(email).expect("an address"));
        self.marks.insert(hash.clone());
        hash
    }

    async fn seed(&mut self, pool: &PgPool, email: &str, two_factor: bool) -> String {
        self.secrets.push(email.to_owned());
        let hash = service::bootstrap::argon2_hasher(&self.stack.config)
            .hash(PASSWORD)
            .await
            .expect("a hash");
        let id = UuidV7Generator.generate().to_string();
        sqlx::query(
            "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
             VALUES ($1::uuid, $2, $3, 'TU', $4, true, true)",
        )
        .bind(&id)
        .bind(email)
        .bind(normalize_email(email))
        .bind(hash)
        .execute(pool)
        .await
        .expect("the user is stored");
        if two_factor {
            let sealed = AesGcmSecretCipher::new("v1", TWO_FACTOR_KEY)
                .expect("the key")
                .encrypt(TOTP_SECRET)
                .expect("sealed");
            sqlx::query(
                "UPDATE users SET two_factor_enabled = true, two_factor_secret = $1 WHERE id = $2::uuid",
            )
            .bind(sealed)
            .bind(&id)
            .execute(pool)
            .await
            .expect("the secret is stored");
            let hash = Argon2RecoveryCodeHasher::new()
                .hash(RECOVERY_CODE)
                .await
                .expect("a hash");
            sqlx::query("INSERT INTO recovery_codes (id, user_id, code_hash) VALUES ($1, $2, $3)")
                .bind(format!("recovery-{id}"))
                .bind(&id)
                .bind(hash)
                .execute(pool)
                .await
                .expect("the recovery code is stored");
        }
        self.marks.insert(id.clone());
        id
    }

    fn totp(&self) -> String {
        Builder::new()
            .with_secret(Secret::try_from_base32(TOTP_SECRET).expect("base32"))
            .with_digits(6)
            .with_skew(0)
            .build_noncompliant()
            .generate(self.stack.now())
            .to_string()
    }

    fn wrong_totp(&self) -> String {
        if self.totp() == "000000" {
            "000001"
        } else {
            "000000"
        }
        .to_owned()
    }

    // The operations, over the wire of the case.

    async fn sign_in(&mut self, email: &str, password: &str) -> Outcome {
        let outcome = match self.wire {
            Wire::Rest => {
                let reply = self
                    .stack
                    .post("/api/signin", json!({"email": email, "password": password}))
                    .await;
                rest_outcome(&reply)
            }
            Wire::GraphQl => {
                let query = format!(
                    "mutation {{ signInUser(input: {{email: {}, password: {}}}) {{ user {{ accessToken refreshToken pendingSessionId }} }} }}",
                    literal(email),
                    literal(password)
                );
                let reply = self.stack.graphql(&query, None).await;
                graphql_outcome(&reply, "signInUser")
            }
        };
        self.remember(&outcome);
        outcome
    }

    async fn refresh(&mut self, token: &str) -> Outcome {
        let outcome = match self.wire {
            Wire::Rest => {
                let reply = self
                    .stack
                    .post("/api/token", json!({"refreshToken": token}))
                    .await;
                rest_outcome(&reply)
            }
            Wire::GraphQl => {
                let query = format!(
                    "mutation {{ refreshTokenUser(input: {{refreshToken: {}}}) {{ user {{ accessToken refreshToken }} }} }}",
                    literal(token)
                );
                let reply = self.stack.graphql(&query, None).await;
                graphql_outcome(&reply, "refreshTokenUser")
            }
        };
        self.remember(&outcome);
        outcome
    }

    async fn complete_two_factor(&mut self, pending: &str, code: &str) -> Outcome {
        let outcome = match self.wire {
            Wire::Rest => {
                let reply = self
                    .stack
                    .post(
                        "/api/signin/2fa",
                        json!({"pendingSessionId": pending, "twoFactorCode": code}),
                    )
                    .await;
                rest_outcome(&reply)
            }
            Wire::GraphQl => {
                let query = format!(
                    "mutation {{ completeTwoFactorUser(input: {{pendingSessionId: {}, twoFactorCode: {}}}) {{ user {{ accessToken refreshToken }} }} }}",
                    literal(pending),
                    literal(code)
                );
                let reply = self.stack.graphql(&query, None).await;
                graphql_outcome(&reply, "completeTwoFactorUser")
            }
        };
        self.remember(&outcome);
        outcome
    }

    async fn sign_out(&self, access_token: &str, everywhere: bool) -> bool {
        match self.wire {
            Wire::Rest => {
                let path = if everywhere {
                    "/api/signout/all"
                } else {
                    "/api/signout"
                };
                let reply = self
                    .stack
                    .send(crate::in_process::Call {
                        method: "POST",
                        path,
                        bearer: Some(access_token),
                        body: None,
                    })
                    .await;
                reply.status < 300
            }
            Wire::GraphQl => {
                let name = if everywhere {
                    "signOutAllUser"
                } else {
                    "signOutUser"
                };
                let query = format!("mutation {{ {name}(input: {{}}) {{ user {{ success }} }} }}");
                let reply = self.stack.graphql(&query, Some(access_token)).await;
                reply.json().get("errors").is_none()
            }
        }
    }

    async fn delete_account(&self, access_token: &str, id: &str) -> bool {
        match self.wire {
            Wire::Rest => {
                let reply = self
                    .stack
                    .send(crate::in_process::Call {
                        method: "DELETE",
                        path: &format!("/api/users/{id}"),
                        bearer: Some(access_token),
                        body: None,
                    })
                    .await;
                reply.status < 300
            }
            Wire::GraphQl => {
                let query = format!(
                    "mutation {{ deleteUser(input: {{id: {}}}) {{ clientMutationId }} }}",
                    literal(&format!("/api/users/{id}"))
                );
                let reply = self.stack.graphql(&query, Some(access_token)).await;
                reply.json().get("errors").is_none()
            }
        }
    }

    async fn request_reset(&self, email: &str) -> bool {
        match self.wire {
            Wire::Rest => {
                self.stack
                    .post("/api/reset-password", json!({"email": email}))
                    .await
                    .status
                    < 300
            }
            Wire::GraphQl => {
                let query = format!(
                    "mutation {{ requestPasswordResetUser(input: {{email: {}}}) {{ clientMutationId }} }}",
                    literal(email)
                );
                self.stack
                    .graphql(&query, None)
                    .await
                    .json()
                    .get("errors")
                    .is_none()
            }
        }
    }

    async fn confirm_reset(&self, token: &str, password: &str) -> bool {
        match self.wire {
            Wire::Rest => {
                self.stack
                    .post(
                        "/api/reset-password/confirm",
                        json!({"token": token, "newPassword": password}),
                    )
                    .await
                    .status
                    < 300
            }
            Wire::GraphQl => {
                let query = format!(
                    "mutation {{ confirmPasswordResetUser(input: {{token: {}, newPassword: {}}}) {{ clientMutationId }} }}",
                    literal(token),
                    literal(password)
                );
                self.stack
                    .graphql(&query, None)
                    .await
                    .json()
                    .get("errors")
                    .is_none()
            }
        }
    }

    fn remember(&mut self, outcome: &Outcome) {
        self.keep_secret(outcome.access_token.as_ref());
        self.keep_secret(outcome.refresh_token.as_ref());
        self.keep_secret(outcome.pending_session_id.as_ref());
    }
}

fn rest_outcome(reply: &Reply) -> Outcome {
    let body = reply.json();
    Outcome {
        accepted: reply.status < 300,
        access_token: text(&body["access_token"]),
        refresh_token: text(&body["refresh_token"]),
        pending_session_id: text(&body["pending_session_id"]),
    }
}

fn graphql_outcome(reply: &Reply, mutation: &str) -> Outcome {
    let body = reply.json();
    let user = &body["data"][mutation]["user"];
    Outcome {
        accepted: body.get("errors").is_none() && !user.is_null(),
        access_token: text(&user["accessToken"]),
        refresh_token: text(&user["refreshToken"]),
        pending_session_id: text(&user["pendingSessionId"]),
    }
}

/// The plaintext token of the newest reset mail that was queued.
async fn mailed_token(pool: &PgPool, case: &Case) -> String {
    let row = sqlx::query(
        "SELECT event_id, event_type, subscriber, role, payload FROM mail_deliveries \
         WHERE event_type = 'user.password_reset_email_sent' \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("a reset mail was queued");
    let key = DeliveryKey {
        event_id: Uuid::from_uuid(row.get("event_id")),
        event_type: row.get("event_type"),
        subscriber: row.get("subscriber"),
        role: row.get("role"),
    };
    let sealed: String = row.get("payload");
    let opened = PayloadCipher::new(case.stack.config.mail.payload_encryption_key.expose())
        .open(&sealed, &associated_data(&key))
        .expect("the payload opens");
    let payload: Value = serde_json::from_slice(&opened).expect("JSON");
    payload["variables"]["tokenValue"]
        .as_str()
        .expect("the reset mail carries its token")
        .to_owned()
}

async fn run(pool: PgPool, wire: Wire, tag: &str) {
    capture_logs();
    let url = database_url(&pool).await;
    let mut case = Case::new(Stack::new(&url), wire);
    let alice = format!("audit-{tag}-alice@redaction.example");
    let bob = format!("audit-{tag}-bob@redaction.example");
    let carol = format!("audit-{tag}-carol@redaction.example");
    let ghost = format!("audit-{tag}-ghost@redaction.example");
    let alice_id = case.seed(&pool, &alice, false).await;
    let bob_id = case.seed(&pool, &bob, true).await;
    let carol_id = case.seed(&pool, &carol, false).await;
    let ghost_ref = case.account_ref(&ghost);
    case.secrets.push(ghost.clone());

    // Sign-in failure of an account and of an address that has none.
    let mark = case.mark();
    assert!(!case.sign_in(&alice, &WRONG_PASSWORD).await.accepted);
    assert!(!case.sign_in(&ghost, &WRONG_PASSWORD).await.accepted);
    assert_eq!(
        case.events_since(mark),
        ["auth.signin.failure", "auth.signin.failure"]
    );
    let lines = case.mine();
    assert_eq!(lines[0]["user_id"], alice_id.as_str());
    assert_eq!(lines[0]["reason"], "invalid_credentials");
    assert_eq!(lines[0]["client_ip"], "203.0.113.7");
    assert_eq!(lines[1]["account_ref"], ghost_ref.as_str());
    assert!(lines[1].get("user_id").is_none());

    // Sign-in success, refresh, and the reuse of the superseded token.
    let mark = case.mark();
    let first = case.sign_in(&alice, PASSWORD).await;
    assert!(first.accepted);
    assert_eq!(case.events_since(mark), ["auth.signin.success"]);
    assert!(case.mine()[mark]["session_id"].is_string());
    // The client moves: the lines from here on name its new address, also those of the session
    // that was opened from the old one.
    case.stack = case.stack.with_peer(MOVED);
    let moved = case.mark();
    let mark = moved;
    let second = case.refresh(first.refresh_token.as_deref().unwrap()).await;
    assert!(second.accepted);
    assert_eq!(case.events_since(mark), ["auth.token.refresh"]);
    case.stack
        .clock
        .advance(std::time::Duration::from_secs(120));
    let mark = case.mark();
    let replay = case.refresh(first.refresh_token.as_deref().unwrap()).await;
    assert!(!replay.accepted);
    assert_eq!(case.events_since(mark), ["auth.token.refresh.reuse"]);
    let reuse = &case.mine()[mark];
    assert_eq!(reuse["level"], "ERROR");
    assert_eq!(reuse["user_id"], alice_id.as_str());

    // Session revocation of one session.
    let signed_in = case.sign_in(&alice, PASSWORD).await;
    let mark = case.mark();
    assert!(
        case.sign_out(signed_in.access_token.as_deref().unwrap(), false)
            .await
    );
    assert_eq!(case.events_since(mark), ["auth.session.revoked"]);

    // A refused change: the account of another user.
    let signed_in = case.sign_in(&alice, PASSWORD).await;
    let mark = case.mark();
    assert!(
        !case
            .delete_account(signed_in.access_token.as_deref().unwrap(), &bob_id)
            .await
    );
    assert_eq!(case.events_since(mark), ["auth.account.change_refused"]);
    let refused = &case.mine()[mark];
    assert_eq!(refused["user_id"], alice_id.as_str());
    assert_eq!(refused["reason"], "forbidden");

    // Then the sign-out of every session.
    let mark = case.mark();
    assert!(
        case.sign_out(signed_in.access_token.as_deref().unwrap(), true)
            .await
    );
    assert_eq!(case.events_since(mark), ["auth.session.revoked"]);

    // Password reset: requested, then completed.
    let mark = case.mark();
    assert!(case.request_reset(&alice).await);
    assert_eq!(
        case.events_settled(mark, 1).await,
        ["auth.password_reset.requested"]
    );
    let token = mailed_token(&pool, &case).await;
    case.secrets.push(token.clone());
    let mark = case.mark();
    assert!(case.confirm_reset(&token, NEW_PASSWORD).await);
    assert_eq!(case.events_since(mark), ["auth.password_reset.completed"]);

    // Lockout: 19 failures do not lock, the 20th does.
    let mark = case.mark();
    for attempt in 1..=19 {
        let outcome = case.sign_in(&carol, &WRONG_PASSWORD).await;
        assert!(!outcome.accepted, "attempt {attempt}");
    }
    assert!(
        case.events_since(mark)
            .iter()
            .all(|event| event == "auth.signin.failure")
    );
    let mark = case.mark();
    assert!(!case.sign_in(&carol, &WRONG_PASSWORD).await.accepted);
    assert_eq!(
        case.events_since(mark),
        ["auth.signin.failure", "auth.lockout"]
    );
    assert_eq!(
        case.mine()[mark.saturating_add(1)]["user_id"],
        carol_id.as_str()
    );

    // Second factor: refused, accepted, and a recovery code.
    let pending = case
        .sign_in(&bob, PASSWORD)
        .await
        .pending_session_id
        .unwrap();
    let mark = case.mark();
    let code = case.wrong_totp();
    assert!(!case.complete_two_factor(&pending, &code).await.accepted);
    assert_eq!(case.events_since(mark), ["auth.2fa.failure"]);
    let pending = case
        .sign_in(&bob, PASSWORD)
        .await
        .pending_session_id
        .unwrap();
    let mark = case.mark();
    let code = case.totp();
    case.secrets.push(code.clone());
    assert!(case.complete_two_factor(&pending, &code).await.accepted);
    assert_eq!(
        case.events_since(mark),
        ["auth.2fa.success", "auth.signin.success"]
    );
    let pending = case
        .sign_in(&bob, PASSWORD)
        .await
        .pending_session_id
        .unwrap();
    let mark = case.mark();
    assert!(
        case.complete_two_factor(&pending, RECOVERY_CODE)
            .await
            .accepted
    );
    assert_eq!(
        case.events_since(mark),
        [
            "auth.recovery_code.used",
            "auth.2fa.success",
            "auth.signin.success"
        ]
    );
    assert_eq!(case.mine()[mark]["user_id"], bob_id.as_str());

    // The address of the caller in every line, only the allow-listed fields, and no secret in any
    // line of the process.
    for (index, line) in case.mine().iter().enumerate() {
        let address = if index < moved {
            "203.0.113.7".to_owned()
        } else {
            MOVED.to_string()
        };
        assert_eq!(line["client_ip"], address, "{line}");
        for field in line.as_object().unwrap().keys() {
            assert!(
                ALLOWED_FIELDS.contains(&field.as_str()),
                "{field} in {line}"
            );
        }
    }
    let logged = captured_text();
    for (index, secret) in case.secrets.iter().enumerate() {
        assert!(
            !logged.contains(secret.as_str()),
            "secret number {index} of the case was logged"
        );
    }
    for address in [&alice, &bob, &carol, &ghost] {
        let local = address.split('@').next().unwrap();
        assert!(!logged.contains(local), "{local} was logged");
    }
}

/// In a cluster the peer is always a gateway pod, so only the header names the client. The left
/// entry is what a client sent itself; the gateway appended the right one.
#[sqlx::test(migrator = "MIGRATOR")]
async fn behind_the_gateway_a_line_names_the_client_that_the_gateway_saw(pool: PgPool) {
    capture_logs();
    let url = database_url(&pool).await;
    let stack = Stack::new(&url).with_peer(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut case = Case::new(stack, Wire::Rest);
    let email = "audit-gateway@redaction.example";
    case.seed(&pool, email, false).await;

    for (sent, client) in [
        ("203.0.113.40", "203.0.113.40"),
        ("198.51.100.41", "198.51.100.41"),
        ("203.0.113.40, 198.51.100.42", "198.51.100.42"),
    ] {
        case.stack = case.stack.with_header("x-forwarded-for", sent);
        let mark = case.mark();
        assert!(!case.sign_in(email, &WRONG_PASSWORD).await.accepted);
        assert_eq!(case.events_since(mark), ["auth.signin.failure"]);
        assert_eq!(case.mine()[mark]["client_ip"], client, "{sent}");
    }
}

/// The reset is stored after the answer, in a task of its own.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_reset_request_is_audited_with_the_trace_id_of_its_request(pool: PgPool) {
    capture_logs();
    let url = database_url(&pool).await;
    let trace_id = "0af7651916cd43dd8448eb211c80319c";
    let stack =
        Stack::new(&url).with_header("traceparent", &format!("00-{trace_id}-b7ad6b7169203331-01"));
    let mut case = Case::new(stack, Wire::Rest);
    let email = "audit-trace@redaction.example";
    case.seed(&pool, email, false).await;

    assert!(case.request_reset(email).await);

    assert_eq!(
        case.events_settled(0, 1).await,
        ["auth.password_reset.requested"]
    );
    assert_eq!(case.mine()[0]["trace_id"], trace_id);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_event_is_audited_over_rest_without_a_secret_in_the_logs(pool: PgPool) {
    run(pool, Wire::Rest, "rest").await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_event_is_audited_over_graphql_without_a_secret_in_the_logs(pool: PgPool) {
    run(pool, Wire::GraphQl, "graphql").await;
}
