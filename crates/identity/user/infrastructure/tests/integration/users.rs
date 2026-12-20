use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::user::{User, UserRecord, UserRepository as _, UserRepositoryError};
use user_infrastructure::persistence::PgUserRepository;

use crate::support::{busy_pool, id, record, user};

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_saved_user_reads_back_by_id_and_by_address_with_every_field(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "Ann@Example.com")).await.unwrap();

    let by_id = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    let by_email = users
        .find_by_email("Ann@Example.com")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(by_id.record(), &record(1, "Ann@Example.com"));
    assert_eq!(by_email.record(), &record(1, "Ann@Example.com"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_optional_field_that_is_unset_stays_unset(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    let bare = UserRecord {
        confirmed: false,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: None,
        pending_email: None,
        avatar_key: None,
        ..record(2, "bare@example.com")
    };
    users.save(&User::restore(bare.clone())).await.unwrap();

    let found = users.find_by_id(&id(2).to_string()).await.unwrap().unwrap();

    assert_eq!(found.record(), &bare);
    assert!(found.has_password());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_save_replaces_the_row_and_reports_the_previous_address(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    let first = users.save(&user(1, "old@example.com")).await.unwrap();

    let second = users.save(&user(1, "new@example.com")).await.unwrap();

    assert_eq!(first.previous_email, None);
    assert_eq!(second.previous_email.as_deref(), Some("old@example.com"));
    assert!(
        users
            .find_by_email("old@example.com")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        users
            .find_by_email("new@example.com")
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn two_concurrent_registrations_of_one_address_in_different_case_leave_one_winner(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let users = PgUserRepository::new(busy_pool(options, connect).await);
    let (first, second) = (user(1, "Race@Example.com"), user(2, "race@EXAMPLE.com"));

    let (a, b) = tokio::join!(users.save(&first), users.save(&second));

    let results = <[_; 2]>::from((a, b));
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    let loser = results
        .into_iter()
        .find_map(Result::err)
        .expect("one registration lost");
    assert!(matches!(loser, UserRepositoryError::DuplicateEmail { .. }));
    assert_eq!(
        users
            .find_by_email_case_insensitive("RACE@example.com")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_duplicate_names_the_address_of_the_refused_user(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "taken@example.com")).await.unwrap();

    let refused = users
        .save(&user(2, " Taken@Example.com "))
        .await
        .unwrap_err();

    assert_eq!(
        refused,
        UserRepositoryError::DuplicateEmail {
            email: " Taken@Example.com ".to_owned()
        }
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn changing_an_address_onto_one_that_is_taken_is_a_duplicate(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "a@example.com")).await.unwrap();
    users.save(&user(2, "b@example.com")).await.unwrap();

    let refused = users.save(&user(2, "A@example.com")).await.unwrap_err();

    assert!(matches!(
        refused,
        UserRepositoryError::DuplicateEmail { .. }
    ));
    let kept = users.find_by_id(&id(2).to_string()).await.unwrap().unwrap();
    assert_eq!(kept.email(), "b@example.com");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn users_with_an_empty_normalised_address_do_not_collide(pool: PgPool) {
    let users = PgUserRepository::new(pool);

    users.save(&user(1, "")).await.unwrap();
    users.save(&user(2, "  ")).await.unwrap();

    assert!(
        users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        users
            .find_by_id(&id(2).to_string())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        users
            .find_by_email_case_insensitive(" ")
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_exact_lookup_is_case_sensitive_and_the_other_lookups_are_not(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "Mixed@Example.com")).await.unwrap();
    users.save(&user(2, "other@example.com")).await.unwrap();

    assert!(
        users
            .find_by_email("mixed@example.com")
            .await
            .unwrap()
            .is_none()
    );
    let any_case = users
        .find_by_email_case_insensitive("  MIXED@example.COM ")
        .await
        .unwrap();
    let many = users
        .find_by_emails(&[
            "MIXED@example.com".to_owned(),
            "mixed@example.com".to_owned(),
            "other@example.com".to_owned(),
            "nobody@example.com".to_owned(),
        ])
        .await
        .unwrap();

    assert_eq!(any_case.len(), 1);
    assert_eq!(any_case[0].id(), id(1));
    assert_eq!(many.len(), 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_malformed_id_is_not_found_and_not_a_query_error(pool: PgPool) {
    let users = PgUserRepository::new(pool);

    assert!(users.find_by_id("not-a-uuid").await.unwrap().is_none());
    assert!(
        users
            .find_by_id("1; DROP TABLE users")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        users
            .find_by_id(&id(9).to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_deleted_user_is_gone_and_its_address_is_free_again(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "gone@example.com")).await.unwrap();

    users.delete(&user(1, "gone@example.com")).await.unwrap();

    assert!(
        users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_none()
    );
    users.save(&user(2, "gone@example.com")).await.unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_write_joins_the_transaction_it_is_given(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let mut transaction = pool.begin().await.unwrap();
    users
        .save_on(&mut transaction, &user(1, "tx@example.com"))
        .await
        .unwrap();
    transaction.rollback().await.unwrap();

    assert!(
        users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_stored_avatar_key_that_the_model_refuses_is_a_read_error(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    users.save(&user(1, "ann@example.com")).await.unwrap();
    sqlx::query("UPDATE users SET avatar_key = 'not-a-key'")
        .execute(&pool)
        .await
        .unwrap();

    let found = users.find_by_id(&id(1).to_string()).await;

    assert!(found.is_err());
}

#[tokio::test]
async fn saving_with_a_database_that_is_not_there_is_unavailable() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap();
    let users = PgUserRepository::new(pool);

    assert_eq!(
        users.save(&user(1, "ann@example.com")).await,
        Err(UserRepositoryError::Unavailable)
    );
}

/// The record of `n` with the secret `secret` and the replay watermark `step`.
fn with_watermark(n: u128, secret: Option<&str>, step: Option<i64>) -> User {
    User::restore(UserRecord {
        two_factor_secret: secret.map(str::to_owned),
        last_accepted_totp_timestep: step,
        ..record(n, "watermark@example.com")
    })
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_save_of_a_stale_copy_never_moves_the_watermark_of_the_same_secret_back(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users
        .save(&with_watermark(1, Some("sealed-secret"), Some(100)))
        .await
        .unwrap();
    // A second factor was accepted meanwhile: the watermark moved on in the database only.
    users
        .save(&with_watermark(1, Some("sealed-secret"), Some(105)))
        .await
        .unwrap();

    users
        .save(&with_watermark(1, Some("sealed-secret"), Some(100)))
        .await
        .unwrap();

    let found = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    assert_eq!(found.last_accepted_totp_timestep(), Some(105));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_new_or_removed_secret_takes_the_watermark_that_is_saved_with_it(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users
        .save(&with_watermark(1, Some("old-secret"), Some(105)))
        .await
        .unwrap();

    users
        .save(&with_watermark(1, Some("new-secret"), None))
        .await
        .unwrap();
    let renewed = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    users.save(&with_watermark(1, None, None)).await.unwrap();
    let removed = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();

    assert_eq!(renewed.last_accepted_totp_timestep(), None);
    assert_eq!(removed.last_accepted_totp_timestep(), None);
}
