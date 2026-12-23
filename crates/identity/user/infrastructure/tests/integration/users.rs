use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::deletion::UnconfirmedAccounts as _;
use user_domain::user::{
    AccountState, AccountStates as _, User, UserColumn, UserRecord, UserRepository as _,
    UserRepositoryError,
};
use user_infrastructure::persistence::{PgUserRepository, bump_credentials_epoch};

use crate::support::{at, busy_pool, id, record, user};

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
async fn an_account_is_found_only_by_its_exact_address_with_its_identity_and_epoch(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let owner = user(1, "Ann@Example.com");
    users.save(&owner).await.unwrap();
    users.save(&user(2, "bob@example.com")).await.unwrap();
    let mut connection = pool.acquire().await.unwrap();
    bump_credentials_epoch(&mut connection, "Ann@Example.com")
        .await
        .unwrap();
    bump_credentials_epoch(&mut connection, "Ann@Example.com")
        .await
        .unwrap();
    drop(connection);
    let ann = Some(AccountState {
        id: owner.id(),
        credentials_epoch: 2,
    });

    assert_eq!(users.account("Ann@Example.com").await, Ok(ann));
    assert_eq!(users.settled_account("Ann@Example.com").await, Ok(ann));
    for absent in ["ann@example.com", "carol@example.com"] {
        assert_eq!(users.account(absent).await, Ok(None));
        assert_eq!(users.settled_account(absent).await, Ok(None));
    }
    let bob = users.account("bob@example.com").await.unwrap().unwrap();
    assert_eq!(bob.credentials_epoch, 0);

    pool.close().await;
    assert_eq!(
        users.account("Ann@Example.com").await,
        Err(UserRepositoryError::Unavailable)
    );
    assert_eq!(
        users.settled_account("Ann@Example.com").await,
        Err(UserRepositoryError::Unavailable)
    );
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

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_avatar_write_from_an_old_copy_keeps_the_password_a_reset_wrote_since(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "ann@example.com")).await.unwrap();
    let mut stale = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    let mut reset = User::restore(stale.record().clone());
    reset.set_password_hash("$2y$12$reset".to_owned());
    users.save(&reset).await.unwrap();
    stale.set_avatar(None);

    users
        .update_column(&stale, UserColumn::AvatarKey)
        .await
        .unwrap();

    let stored = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    assert_eq!(stored.password_hash(), "$2y$12$reset");
    assert_eq!(stored.avatar_key(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_rehash_replaces_only_the_hash_it_was_computed_from(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users.save(&user(1, "ann@example.com")).await.unwrap();
    let mut stale = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    let read_with = stale.password_hash().to_owned();
    stale.upgrade_password_hash("$argon2id$rehash".to_owned());

    users
        .update_column(
            &stale,
            UserColumn::PasswordHash {
                replacing: &read_with,
            },
        )
        .await
        .unwrap();
    let rehashed = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    let mut reset = User::restore(rehashed.record().clone());
    reset.set_password_hash("$2y$12$reset".to_owned());
    users.save(&reset).await.unwrap();
    users
        .update_column(
            &stale,
            UserColumn::PasswordHash {
                replacing: &read_with,
            },
        )
        .await
        .unwrap();

    assert_eq!(rehashed.password_hash(), "$argon2id$rehash");
    let stored = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    assert_eq!(stored.password_hash(), "$2y$12$reset");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_secret_write_does_not_replace_the_secret_of_an_enabled_factor(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    users
        .save(&with_watermark(1, Some("enabled-secret"), Some(7)))
        .await
        .unwrap();
    let mut stale = with_watermark(1, Some("new-secret"), None);
    stale.set_two_factor_secret(Some("new-secret".to_owned()));

    users
        .update_column(&stale, UserColumn::TwoFactorSecret)
        .await
        .unwrap();

    let stored = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some("enabled-secret"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_secret_write_replaces_the_secret_while_the_factor_is_off(pool: PgPool) {
    let users = PgUserRepository::new(pool);
    let off = User::restore(UserRecord {
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        ..record(1, "ann@example.com")
    });
    users.save(&off).await.unwrap();
    let mut setup = User::restore(off.record().clone());
    setup.set_two_factor_secret(Some("sealed".to_owned()));

    users
        .update_column(&setup, UserColumn::TwoFactorSecret)
        .await
        .unwrap();

    let stored = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some("sealed"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_write_after_the_deletion_does_not_create_the_row_again(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let gone = user(1, "gone@example.com");
    users.save(&gone).await.unwrap();
    users.delete(&gone).await.unwrap();
    let mut connection = pool.acquire().await.unwrap();

    for column in [UserColumn::AvatarKey, UserColumn::TwoFactorSecret] {
        users.update_column(&gone, column).await.unwrap();
    }
    users
        .update_column(&gone, UserColumn::PasswordHash { replacing: "x" })
        .await
        .unwrap();
    let full = users.update_on(&mut connection, &gone).await;

    assert_eq!(full.unwrap_err(), UserRepositoryError::Unavailable);
    assert!(
        users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_full_update_keeps_the_watermark_and_reports_the_previous_address(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    users
        .save(&with_watermark(1, Some("sealed-secret"), Some(105)))
        .await
        .unwrap();
    let mut connection = pool.acquire().await.unwrap();

    let saved = users
        .update_on(
            &mut connection,
            &with_watermark(1, Some("sealed-secret"), Some(100)),
        )
        .await
        .unwrap();

    let stored = users.find_by_id(&id(1).to_string()).await.unwrap().unwrap();
    assert_eq!(
        saved.previous_email.as_deref(),
        Some("watermark@example.com")
    );
    assert_eq!(stored.last_accepted_totp_timestep(), Some(105));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_column_write_fails_as_unavailable_when_the_database_does(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let ann = user(1, "ann@example.com");
    pool.close().await;

    for column in [
        UserColumn::AvatarKey,
        UserColumn::PasswordHash { replacing: "x" },
        UserColumn::TwoFactorSecret,
    ] {
        let written = users.update_column(&ann, column).await;

        assert_eq!(written.unwrap_err(), UserRepositoryError::Unavailable);
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_unconfirmed_accounts_created_before_the_cutoff_are_listed_oldest_first(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    // (number, confirmed, created at)
    for (number, confirmed, created) in [
        (1, false, 20),
        (2, false, 10),
        (3, true, 5),
        (4, false, 100),
        (5, false, 30),
    ] {
        let account = UserRecord {
            confirmed,
            ..record(number, &format!("account{number}@example.com"))
        };
        users.save(&User::restore(account)).await.unwrap();
        sqlx::query("UPDATE users SET created_at = $2 WHERE id = $1")
            .bind(id(number).as_uuid())
            .bind(time::OffsetDateTime::from(at(created)))
            .execute(&pool)
            .await
            .unwrap();
    }

    let all = users.unconfirmed_before(at(100), 10).await.unwrap();
    let first_two = users.unconfirmed_before(at(100), 2).await.unwrap();

    let ids = |found: &[User]| found.iter().map(User::id).collect::<Vec<_>>();
    assert_eq!(ids(&all), [id(2), id(1), id(5)]);
    assert_eq!(ids(&first_two), [id(2), id(1)]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_settled_read_waits_for_an_open_change_and_sees_what_it_left(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    users.save(&user(1, "ann@example.com")).await.unwrap();
    let mut change = pool.begin().await.unwrap();
    bump_credentials_epoch(&mut change, "ann@example.com")
        .await
        .unwrap();
    let reader = users.clone();
    let settling = tokio::spawn(async move { reader.settled_account("ann@example.com").await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    let plain = users.account("ann@example.com").await.unwrap().unwrap();
    assert!(!settling.is_finished(), "the settled read did not wait");
    change.commit().await.unwrap();

    assert_eq!(plain.credentials_epoch, 0);
    let settled = settling.await.unwrap().unwrap().unwrap();
    assert_eq!(settled.credentials_epoch, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn raising_the_epoch_of_an_address_that_no_account_holds_fails(pool: PgPool) {
    let mut connection = pool.acquire().await.unwrap();

    let raised = bump_credentials_epoch(&mut connection, "gone@example.com").await;

    assert!(
        matches!(raised, Err(sqlx::Error::RowNotFound)),
        "{raised:?}"
    );
}
