//! The operations of a signed-in user that the API gateway lets through without a token or a role
//! (`CHECKED_BY_THE_SERVICE` of `service routes-export`). Nothing in front of the service refuses
//! them, so the service itself must: without a token, with a wrong one, with a session that has
//! ended and, for the picture, for the account of somebody else.

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::account_write_races::{Owner, id_of, owner};
use crate::in_process::{Call, Reply, Stack};
use crate::support::database_url;

const BOUNDARY: &str = "gateway-open-routes";

const PHOTO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/e2e/fixtures/avatar/photo.png"
));

/// Two signed-in accounts; the first one has a picture.
struct Scene {
    pool: PgPool,
    stack: Stack,
    ann: Owner,
    ann_avatar: String,
    bob: Owner,
}

impl Scene {
    async fn new(pool: PgPool) -> Self {
        let stack = Stack::new(&database_url(&pool).await);
        let ann = owner(&stack, &pool, "ann@example.com").await;
        let bob = owner(&stack, &pool, "bob@example.com").await;
        let ann_avatar = format!("/api/users/{}/avatar", id_of(&pool, &ann).await);
        let scene = Self {
            pool,
            stack,
            ann,
            ann_avatar,
            bob,
        };
        let stored = scene.upload(&scene.ann).await;
        assert_eq!(stored.status, 200, "{}", stored.body);
        scene
    }

    /// The three operations, each without a body.
    fn operations(&self) -> [(&str, &str); 3] {
        [
            ("POST", "/api/signout"),
            ("POST", &self.ann_avatar),
            ("DELETE", &self.ann_avatar),
        ]
    }

    async fn call(&self, (method, path): (&str, &str), bearer: Option<&str>) -> Reply {
        let call = Call {
            method,
            path,
            bearer,
            body: None,
        };
        self.stack.send(call).await
    }

    /// Sends a valid picture for the first account with the token of `caller`.
    async fn upload(&self, caller: &Owner) -> Reply {
        let head = format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"avatar\"; \
             filename=\"photo.png\"\r\nContent-Type: image/png\r\n\r\n"
        );
        let tail = format!("\r\n--{BOUNDARY}--\r\n");
        let content = [head.as_bytes(), PHOTO, tail.as_bytes()].concat();
        let media_type = format!("multipart/form-data; boundary={BOUNDARY}");
        let call = Call {
            method: "POST",
            path: &self.ann_avatar,
            bearer: Some(&caller.token),
            body: None,
        };
        self.stack
            .send_held(call, (&media_type, content), async {})
            .await
    }

    /// The accounts and the sessions as they are stored.
    async fn stored(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT u::text FROM users u UNION ALL SELECT s::text FROM auth_sessions s ORDER BY 1",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// Expects a 401 for each of the three operations and nothing written.
    async fn all_unauthenticated(&self, bearer: Option<&str>) {
        let before = self.stored().await;
        for operation in self.operations() {
            let reply = self.call(operation, bearer).await;
            assert_eq!(reply.status, 401, "{operation:?}: {}", reply.body);
        }
        assert_eq!(self.stored().await, before);
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_caller_without_a_token_or_with_a_wrong_one_is_refused(pool: PgPool) {
    let scene = Scene::new(pool).await;

    scene.all_unauthenticated(None).await;
    scene.all_unauthenticated(Some("not-a-token")).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_whose_session_was_revoked_is_refused(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let signed_out = scene
        .call(("POST", "/api/signout"), Some(&scene.ann.token))
        .await;
    assert_eq!(signed_out.status, 204, "{}", signed_out.body);

    scene.all_unauthenticated(Some(&scene.ann.token)).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_picture_of_another_user_can_be_neither_replaced_nor_removed(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let before = scene.stored().await;

    let replaced = scene.upload(&scene.bob).await;
    let removed = scene
        .call(("DELETE", &scene.ann_avatar), Some(&scene.bob.token))
        .await;

    assert_eq!(replaced.status, 403, "{}", replaced.body);
    assert_eq!(removed.status, 403, "{}", removed.body);
    assert_eq!(scene.stored().await, before);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_out_ends_the_session_of_its_caller_only(pool: PgPool) {
    let scene = Scene::new(pool).await;
    let signed_out = scene
        .call(("POST", "/api/signout"), Some(&scene.bob.token))
        .await;
    assert_eq!(signed_out.status, 204, "{}", signed_out.body);

    let removed = scene
        .call(("DELETE", &scene.ann_avatar), Some(&scene.ann.token))
        .await;

    assert_eq!(removed.status, 204, "{}", removed.body);
}
