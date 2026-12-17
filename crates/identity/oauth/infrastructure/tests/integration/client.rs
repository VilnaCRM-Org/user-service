//! The client registry against PostgreSQL.

use oauth_domain::client::RedirectUri;
use oauth_domain::grant::Grant;
use oauth_domain::repository::{ClientFilter, ClientRepository as _};
use oauth_domain::scope::Scope;
use oauth_infrastructure::persistence::client::PgClientRepository;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;

use crate::support::{client, client_id};

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_saved_client_is_found_as_it_was_saved(pool: PgPool) {
    let clients = PgClientRepository::new(pool);
    let saved = client("alpha");

    clients.save(&saved).await.unwrap();

    assert_eq!(
        clients.find(&client_id("alpha")).await.unwrap(),
        Some(saved)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_client_is_not_found(pool: PgPool) {
    let clients = PgClientRepository::new(pool);

    assert_eq!(clients.find(&client_id("nobody")).await.unwrap(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn saving_again_replaces_the_client(pool: PgPool) {
    let clients = PgClientRepository::new(pool.clone());
    clients.save(&client("alpha")).await.unwrap();
    let mut changed = client("alpha").with_grants(vec![Grant::ClientCredentials]);
    changed.active = false;
    changed.allow_plain_text_pkce = true;
    changed.secret = None;

    clients.save(&changed).await.unwrap();

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth2_clients")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(
        clients.find(&client_id("alpha")).await.unwrap(),
        Some(changed)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_client_with_empty_lists_comes_back_with_empty_lists(pool: PgPool) {
    let clients = PgClientRepository::new(pool);
    let bare = oauth_domain::client::Client::new(client_id("bare"), "Bare".to_owned(), None);

    clients.save(&bare).await.unwrap();

    assert_eq!(clients.find(&client_id("bare")).await.unwrap(), Some(bare));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_removed_client_is_gone(pool: PgPool) {
    let clients = PgClientRepository::new(pool);
    clients.save(&client("alpha")).await.unwrap();

    clients.remove(&client_id("alpha")).await.unwrap();

    assert_eq!(clients.find(&client_id("alpha")).await.unwrap(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_list_without_criteria_has_every_client_in_order(pool: PgPool) {
    let clients = PgClientRepository::new(pool);
    clients.save(&client("beta")).await.unwrap();
    clients.save(&client("alpha")).await.unwrap();

    let all = clients.list(&ClientFilter::default()).await.unwrap();

    let ids: Vec<&str> = all.iter().map(|client| client.id.as_str()).collect();
    assert_eq!(ids, ["alpha", "beta"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_list_keeps_the_clients_that_hold_every_criterion(pool: PgPool) {
    let clients = PgClientRepository::new(pool);
    clients.save(&client("alpha")).await.unwrap();
    clients
        .save(
            &client("beta")
                .with_grants(vec![Grant::ClientCredentials])
                .with_scopes(vec![Scope::Email])
                .with_redirect_uris(vec![RedirectUri::parse("https://other.example").unwrap()]),
        )
        .await
        .unwrap();

    let by_grant = ClientFilter {
        grants: vec![Grant::ClientCredentials],
        ..ClientFilter::default()
    };
    let by_scopes = ClientFilter {
        scopes: vec![Scope::Email, Scope::Profile],
        ..ClientFilter::default()
    };
    let by_uri = ClientFilter {
        redirect_uris: vec![RedirectUri::parse("https://example.com").unwrap()],
        ..ClientFilter::default()
    };
    let none = ClientFilter {
        grants: vec![Grant::ClientCredentials, Grant::AuthorizationCode],
        ..ClientFilter::default()
    };

    let ids = |found: Vec<oauth_domain::client::Client>| -> Vec<String> {
        found.iter().map(|client| client.id.to_string()).collect()
    };
    assert_eq!(ids(clients.list(&by_grant).await.unwrap()), ["beta"]);
    assert_eq!(ids(clients.list(&by_scopes).await.unwrap()), ["alpha"]);
    assert_eq!(ids(clients.list(&by_uri).await.unwrap()), ["alpha"]);
    assert_eq!(clients.list(&none).await.unwrap(), Vec::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_stored_password_grant_is_dropped_when_the_client_is_read(pool: PgPool) {
    sqlx::query(
        "INSERT INTO oauth2_clients (identifier, name, secret, redirect_uris, grants, scopes, \
         active, allow_plain_text_pkce) VALUES ('legacy', 'Legacy', NULL, '[]', \
         '[\"authorization_code\",\"password\"]', '[\"email\"]', TRUE, FALSE)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let clients = PgClientRepository::new(pool);

    let found = clients.find(&client_id("legacy")).await.unwrap().unwrap();

    assert_eq!(found.grants, vec![Grant::AuthorizationCode]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_clear_text_secret_cannot_be_stored(pool: PgPool) {
    let attempt = sqlx::query(
        "INSERT INTO oauth2_clients (identifier, name, secret, active, allow_plain_text_pkce) \
         VALUES ('plain', 'Plain', 'ClientCredSecret', TRUE, FALSE)",
    )
    .execute(&pool)
    .await;

    assert!(attempt.is_err());
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_tables_fails_every_operation(pool: PgPool) {
    let clients = PgClientRepository::new(pool);
    let id = client_id("alpha");

    assert!(clients.find(&id).await.is_err());
    assert!(clients.save(&client("alpha")).await.is_err());
    assert!(clients.remove(&id).await.is_err());
    assert!(clients.list(&ClientFilter::default()).await.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_stored_row_the_model_refuses_is_a_store_error(pool: PgPool) {
    sqlx::query(
        "INSERT INTO oauth2_clients (identifier, name, grants, active, allow_plain_text_pkce) \
         VALUES ('broken', 'Broken', '{\"a\":1}', TRUE, FALSE)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let clients = PgClientRepository::new(pool);

    assert!(clients.find(&client_id("broken")).await.is_err());
    assert!(clients.list(&ClientFilter::default()).await.is_err());
}
