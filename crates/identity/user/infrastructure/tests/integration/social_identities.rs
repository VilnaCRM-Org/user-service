use std::sync::Arc;

use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::valkey::ValkeyStore;
use sqlx::PgPool;
use sqlx::Row as _;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::deletion::{AccountRemoval, AccountRemover as _, UserDeletionCleanup};
use user_domain::social::{
    EventsFailed, LinkGuard, SocialEventSink as _, SocialIdentity, SocialIdentityError,
    SocialIdentityRepository as _, SocialProvider, SocialUnlinkRepository as _,
    UnlinkedSocialIdentity,
};
use user_domain::user::UserRepository as _;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PgAccountRemover, PgSocialEvents, PgSocialIdentities, PgSocialUnlinks, PgUserRepository,
    SocialIdentityCleanup, unlink_all,
};

use crate::support::{WRITERS, at, busy_pool, id, user, valkey_settings};

fn identity(
    number: u32,
    provider: SocialProvider,
    provider_id: &str,
    user_id: &str,
) -> SocialIdentity {
    SocialIdentity::new(
        format!("identity-{number}"),
        provider,
        provider_id.to_owned(),
        user_id.to_owned(),
        at(u64::from(number)),
    )
}

fn tombstone(number: u32, of: &SocialIdentity, seconds: u64) -> UnlinkedSocialIdentity {
    UnlinkedSocialIdentity {
        id: format!("tombstone-{number}"),
        provider: of.provider,
        provider_id: of.provider_id.clone(),
        user_id: of.user_id.clone(),
        unlinked_at: at(seconds),
    }
}

/// A stored user, whose links the guarded write accepts.
async fn stored_owner(pool: &PgPool) -> String {
    let owner = user(1, "relink@example.com");
    PgUserRepository::new(pool.clone())
        .save(&owner)
        .await
        .unwrap();
    owner.id().to_string()
}

/// The link that undoes an unlink, guarded by the address of [`stored_owner`].
async fn relink(
    links: &PgSocialIdentities,
    link: &SocialIdentity,
    record: &UnlinkedSocialIdentity,
) -> Result<bool, SocialIdentityError> {
    let guard = LinkGuard::Address("relink@example.com");
    links.link_if_unchanged(link, Some(record), guard).await
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let statement = match table {
        "social_identities" => "SELECT count(*) AS n FROM social_identities",
        "social_identity_unlinks" => "SELECT count(*) AS n FROM social_identity_unlinks",
        other => panic!("no counter for {other}"),
    };
    sqlx::query(statement)
        .fetch_one(pool)
        .await
        .unwrap()
        .get("n")
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_link_is_found_by_account_by_user_and_in_the_order_it_was_made(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool);
    let github = identity(1, SocialProvider::Github, "gh-1", "user-1");
    let google = identity(2, SocialProvider::Google, "g-1", "user-1");
    let other = identity(3, SocialProvider::Github, "gh-2", "user-2");
    for link in [&google, &github, &other] {
        repository.insert(link).await.unwrap();
    }

    assert_eq!(
        repository
            .find_by_account(SocialProvider::Github, "gh-1")
            .await
            .unwrap(),
        Some(github.clone())
    );
    assert_eq!(
        repository
            .find_by_user_and_provider("user-1", SocialProvider::Google)
            .await
            .unwrap(),
        Some(google.clone())
    );
    assert_eq!(
        repository.find_by_user("user-1").await.unwrap(),
        [github, google]
    );
    assert_eq!(
        repository
            .find_by_account(SocialProvider::Facebook, "gh-1")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        repository
            .find_by_user_and_provider("user-2", SocialProvider::Google)
            .await
            .unwrap(),
        None
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_provider_account_belongs_to_one_user(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool);
    repository
        .insert(&identity(1, SocialProvider::Github, "gh-1", "user-1"))
        .await
        .unwrap();

    assert_eq!(
        repository
            .insert(&identity(2, SocialProvider::Github, "gh-1", "user-2"))
            .await,
        Err(SocialIdentityError::ProviderAccountAlreadyLinked)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_user_has_one_account_per_provider(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool);
    repository
        .insert(&identity(1, SocialProvider::Github, "gh-1", "user-1"))
        .await
        .unwrap();

    assert_eq!(
        repository
            .insert(&identity(2, SocialProvider::Github, "gh-2", "user-1"))
            .await,
        Err(SocialIdentityError::ProviderAlreadyLinked)
    );
    repository
        .insert(&identity(3, SocialProvider::Google, "gh-2", "user-1"))
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_in_touches_the_link_and_a_delete_removes_it(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Twitter, "tw-1", "user-1");
    repository.insert(&link).await.unwrap();

    assert!(repository.touch_last_used(&link.id, at(500)).await.unwrap());
    let missing = repository.touch_last_used("missing", at(500)).await;
    assert_eq!(missing, Ok(false));
    let touched = repository
        .find_by_account(SocialProvider::Twitter, "tw-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(touched.last_used_at, at(500));
    assert_eq!(touched.created_at, link.created_at);

    repository.delete(&link).await.unwrap();
    assert_eq!(count(&pool, "social_identities").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unlink_removes_the_link_and_writes_the_tombstone_in_one_step(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool.clone());
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    repository.insert(&link).await.unwrap();

    repository
        .remove_and_record_unlink(&link, &tombstone(1, &link, 100))
        .await
        .unwrap();

    assert_eq!(count(&pool, "social_identities").await, 0);
    let found = unlinks
        .find("user-1", SocialProvider::Github, "gh-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.unlinked_at, at(100));
    assert_eq!(
        repository
            .remove_and_record_unlink(&link, &tombstone(2, &link, 200))
            .await,
        Err(SocialIdentityError::NotFound)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unlink_that_lost_the_race_leaves_the_first_tombstone_alone(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    repository.insert(&link).await.unwrap();
    repository
        .remove_and_record_unlink(&link, &tombstone(1, &link, 100))
        .await
        .unwrap();

    let lost = repository
        .remove_and_record_unlink(&link, &tombstone(2, &link, 200))
        .await;

    assert_eq!(lost, Err(SocialIdentityError::NotFound));
    let times: Vec<(String, time::OffsetDateTime)> =
        sqlx::query_as("SELECT id, unlinked_at FROM social_identity_unlinks")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(times.len(), 1);
    assert_eq!(times[0].0, "tombstone-1");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_unlinks_of_one_link_exactly_one_wins(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    let repository = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    repository.insert(&link).await.unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for writer in 0..WRITERS {
        let repository = repository.clone();
        let link = link.clone();
        let record = tombstone(
            u32::try_from(writer).unwrap(),
            &link,
            u64::try_from(writer).unwrap().saturating_add(100),
        );
        tasks.spawn(async move { repository.remove_and_record_unlink(&link, &record).await });
    }
    let results = tasks.join_all().await;

    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|result| **result == Err(SocialIdentityError::NotFound))
            .count(),
        WRITERS - 1
    );
    assert_eq!(count(&pool, "social_identities").await, 0);
    assert_eq!(count(&pool, "social_identity_unlinks").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_relink_stores_the_link_and_forgets_the_tombstone_together(pool: PgPool) {
    let owner = stored_owner(&pool).await;
    let repository = PgSocialIdentities::new(pool.clone());
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let old = identity(1, SocialProvider::Github, "gh-1", &owner);
    let record = tombstone(1, &old, 100);
    unlinks.save(&record).await.unwrap();

    relink(
        &repository,
        &identity(2, SocialProvider::Github, "gh-1", &owner),
        &record,
    )
    .await
    .unwrap();

    assert_eq!(count(&pool, "social_identities").await, 1);
    assert_eq!(count(&pool, "social_identity_unlinks").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_relink_that_conflicts_keeps_the_tombstone(pool: PgPool) {
    let account = stored_owner(&pool).await;
    let repository = PgSocialIdentities::new(pool.clone());
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let owner = identity(1, SocialProvider::Github, "gh-1", "user-2");
    repository.insert(&owner).await.unwrap();
    let record = tombstone(
        1,
        &identity(9, SocialProvider::Github, "gh-1", &account),
        100,
    );
    unlinks.save(&record).await.unwrap();

    let account_taken = relink(
        &repository,
        &identity(2, SocialProvider::Github, "gh-1", &account),
        &record,
    )
    .await;
    assert_eq!(
        account_taken,
        Err(SocialIdentityError::ProviderAccountAlreadyLinked)
    );

    repository
        .insert(&identity(3, SocialProvider::Github, "gh-9", &account))
        .await
        .unwrap();
    let provider_taken = relink(
        &repository,
        &identity(4, SocialProvider::Github, "gh-1b", &account),
        &record,
    )
    .await;
    assert_eq!(
        provider_taken,
        Err(SocialIdentityError::ProviderAlreadyLinked)
    );
    assert_eq!(count(&pool, "social_identity_unlinks").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_first_tombstone_of_a_user_and_account_wins(pool: PgPool) {
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let link = identity(1, SocialProvider::Facebook, "fb-1", "user-1");

    unlinks.save(&tombstone(1, &link, 100)).await.unwrap();
    unlinks.save(&tombstone(2, &link, 200)).await.unwrap();

    let found = unlinks
        .find("user-1", SocialProvider::Facebook, "fb-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (found.id.as_str(), found.unlinked_at),
        ("tombstone-1", at(100))
    );
    assert_eq!(count(&pool, "social_identity_unlinks").await, 1);
    assert_eq!(
        unlinks
            .find("user-2", SocialProvider::Facebook, "fb-1")
            .await
            .unwrap(),
        None
    );

    unlinks.delete(&found).await.unwrap();
    assert_eq!(count(&pool, "social_identity_unlinks").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_with_an_unknown_provider_is_an_unavailable_store(pool: PgPool) {
    sqlx::query(
        "INSERT INTO social_identities (id, provider, provider_id, user_id, created_at, last_used_at) \
         VALUES ('x', 'myspace', '1', 'user-1', now(), now())",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO social_identity_unlinks (id, provider, provider_id, user_id, unlinked_at) \
         VALUES ('y', 'myspace', '1', 'user-1', now())",
    )
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(
        PgSocialIdentities::new(pool.clone())
            .find_by_user("user-1")
            .await,
        Err(SocialIdentityError::Unavailable)
    );
    assert_eq!(
        PgSocialUnlinks::new(pool)
            .find("user-1", SocialProvider::Github, "1")
            .await,
        Ok(None)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_deletion_of_a_user_removes_the_links_and_the_tombstones_of_that_user_only(
    pool: PgPool,
) {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    let users = PgUserRepository::new(pool.clone());
    let cached = CachedUserRepository::new(Arc::new(users.clone()), store);
    let remover = PgAccountRemover::new(pool.clone(), cached);
    let owner = user(1, "ann@example.com");
    users.save(&owner).await.unwrap();
    let owner_id = id(1).to_string();
    let repository = PgSocialIdentities::new(pool.clone());
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let mine = identity(1, SocialProvider::Github, "gh-1", &owner_id);
    let other = identity(2, SocialProvider::Github, "gh-2", "someone-else");
    repository.insert(&mine).await.unwrap();
    repository.insert(&other).await.unwrap();
    unlinks
        .save(&tombstone(
            1,
            &identity(3, SocialProvider::Google, "g-1", &owner_id),
            5,
        ))
        .await
        .unwrap();
    unlinks.save(&tombstone(2, &other, 5)).await.unwrap();
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(SocialIdentityCleanup)];

    remover
        .remove(
            &AccountRemoval {
                user: owner,
                revoked_at: at(50),
                outbox: vec![OutboxMessage {
                    id: id(900),
                    topic: "user.events.v1".to_owned(),
                    key: owner_id.clone(),
                    event_type: "user.deleted".to_owned(),
                    payload: "{}".to_owned(),
                    occurred_at: at(5),
                }],
            },
            &cleanups,
        )
        .await
        .unwrap();

    assert_eq!(repository.find_by_user(&owner_id).await.unwrap(), []);
    assert_eq!(
        repository.find_by_user("someone-else").await.unwrap(),
        [other]
    );
    assert_eq!(count(&pool, "social_identity_unlinks").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_store(pool: PgPool) {
    let links = PgSocialIdentities::new(pool.clone());
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    let record = tombstone(1, &link, 1);
    pool.close().await;
    let unavailable = Err(SocialIdentityError::Unavailable);

    assert_eq!(links.insert(&link).await, unavailable);
    assert_eq!(
        links
            .link_if_unchanged(&link, None, LinkGuard::Password("hash"))
            .await,
        Err(SocialIdentityError::Unavailable)
    );
    assert_eq!(
        links.touch_last_used("identity-1", at(2)).await,
        Err(SocialIdentityError::Unavailable)
    );
    assert_eq!(
        links.find_by_account(SocialProvider::Github, "gh-1").await,
        Err(SocialIdentityError::Unavailable)
    );
    assert_eq!(links.find_by_user("user-1").await.map(|_| ()), unavailable);
    assert_eq!(links.delete(&link).await, unavailable);
    assert_eq!(
        links.remove_and_record_unlink(&link, &record).await,
        unavailable
    );
    assert_eq!(unlinks.save(&record).await, unavailable);
    assert_eq!(
        unlinks
            .find("user-1", SocialProvider::Github, "gh-1")
            .await
            .map(|_| ()),
        unavailable
    );
    assert_eq!(unlinks.delete(&record).await, unavailable);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unlink_whose_tombstone_table_fails_is_unavailable_and_keeps_the_link(pool: PgPool) {
    let links = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    links.insert(&link).await.unwrap();
    crate::support::drop_table(&pool, "social_identity_unlinks").await;

    assert_eq!(
        links
            .remove_and_record_unlink(&link, &tombstone(1, &link, 1))
            .await,
        Err(SocialIdentityError::Unavailable)
    );
    assert_eq!(count(&pool, "social_identities").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unlink_whose_link_table_fails_is_unavailable(pool: PgPool) {
    let links = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    crate::support::drop_table(&pool, "social_identities").await;

    assert_eq!(
        links
            .remove_and_record_unlink(&link, &tombstone(1, &link, 1))
            .await,
        Err(SocialIdentityError::Unavailable)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_relink_whose_tombstone_table_fails_is_unavailable(pool: PgPool) {
    let owner = stored_owner(&pool).await;
    let links = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", &owner);
    crate::support::drop_table(&pool, "social_identity_unlinks").await;

    assert_eq!(
        relink(&links, &link, &tombstone(1, &link, 1)).await,
        Err(SocialIdentityError::Unavailable)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_tombstone_table_that_fails_is_an_unavailable_store(pool: PgPool) {
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", "user-1");
    crate::support::drop_table(&pool, "social_identity_unlinks").await;

    assert_eq!(
        unlinks.save(&tombstone(1, &link, 1)).await,
        Err(SocialIdentityError::Unavailable)
    );
}

fn event(number: u128) -> OutboxMessage {
    OutboxMessage {
        id: id(number),
        topic: "user.events.v1".to_owned(),
        key: id(1).to_string(),
        event_type: "oauth.social_identity_linked".to_owned(),
        payload: r#"{"type":"oauth.social_identity_linked"}"#.to_owned(),
        occurred_at: at(5),
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_event_of_a_change_is_appended_to_the_outbox(pool: PgPool) {
    let events = PgSocialEvents::new(pool.clone());

    events.append(event(1)).await.unwrap();

    let rows = sqlx::query("SELECT topic, record_key, event_type, published_at IS NULL AS pending FROM outbox_messages")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<String, _>("topic"), "user.events.v1");
    assert_eq!(rows[0].get::<String, _>("record_key"), id(1).to_string());
    assert_eq!(
        rows[0].get::<String, _>("event_type"),
        "oauth.social_identity_linked"
    );
    assert!(rows[0].get::<bool, _>("pending"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_outbox_that_cannot_be_written_fails_the_append(pool: PgPool) {
    let events = PgSocialEvents::new(pool.clone());
    sqlx::query("DROP TABLE outbox_messages")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(events.append(event(1)).await, Err(EventsFailed));

    pool.close().await;
    assert_eq!(events.append(event(2)).await, Err(EventsFailed));
}

async fn unlink_everything_of_user_1(
    transaction: &mut sqlx::PgTransaction<'_>,
) -> Result<Vec<SocialProvider>, sqlx::Error> {
    let mut numbers = 1..;
    unlink_all(transaction, "user-1", at(10), || {
        format!("tombstone-{}", numbers.next().unwrap())
    })
    .await
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn unlinking_all_removes_every_link_of_the_user_and_records_each_unlink(pool: PgPool) {
    let repository = PgSocialIdentities::new(pool.clone());
    repository
        .insert(&identity(1, SocialProvider::Github, "gh-1", "user-1"))
        .await
        .unwrap();
    repository
        .insert(&identity(2, SocialProvider::Google, "g-1", "user-1"))
        .await
        .unwrap();
    repository
        .insert(&identity(3, SocialProvider::Github, "gh-2", "user-2"))
        .await
        .unwrap();
    let mut transaction = pool.begin().await.unwrap();

    let mut providers = unlink_everything_of_user_1(&mut transaction).await.unwrap();
    transaction.commit().await.unwrap();

    providers.sort_by_key(|provider| provider.as_str());
    assert_eq!(providers, [SocialProvider::Github, SocialProvider::Google]);
    assert_eq!(count(&pool, "social_identities").await, 1);
    assert_eq!(count(&pool, "social_identity_unlinks").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_link_of_a_provider_the_service_does_not_know_fails_the_unlinking_of_all(pool: PgPool) {
    sqlx::query(
        "INSERT INTO social_identities (id, provider, provider_id, user_id, created_at, last_used_at) \
         VALUES ('identity-1', 'myspace', 'ms-1', 'user-1', now(), now())",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut transaction = pool.begin().await.unwrap();

    let result = unlink_everything_of_user_1(&mut transaction).await;

    assert!(
        matches!(result, Err(sqlx::Error::ColumnDecode { ref index, .. }) if index == "provider"),
        "{result:?}"
    );
    transaction.rollback().await.unwrap();
    assert_eq!(count(&pool, "social_identity_unlinks").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_guarded_link_stores_only_for_the_password_that_was_read(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let owner = user(1, "ann@example.com");
    users.save(&owner).await.unwrap();
    let user_id = owner.id().to_string();
    let links = PgSocialIdentities::new(pool.clone());
    let first = identity(1, SocialProvider::Github, "gh-1", &user_id);
    let record = tombstone(1, &first, 1);
    PgSocialUnlinks::new(pool.clone())
        .save(&record)
        .await
        .unwrap();

    assert_eq!(
        links
            .link_if_unchanged(&first, Some(&record), LinkGuard::Password("another"))
            .await,
        Ok(false)
    );
    assert_eq!(
        links
            .link_if_unchanged(
                &first,
                Some(&record),
                LinkGuard::Password(owner.password_hash())
            )
            .await,
        Ok(true)
    );
    assert_eq!(
        links
            .link_if_unchanged(
                &identity(2, SocialProvider::Github, "gh-1", &user_id),
                None,
                LinkGuard::Password(owner.password_hash())
            )
            .await,
        Err(SocialIdentityError::ProviderAccountAlreadyLinked)
    );
    assert_eq!(count(&pool, "social_identity_unlinks").await, 0);
}

/// The sign-in read no unlink, and one of the same provider account was recorded since: the address
/// alone must not undo it.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_link_by_the_address_alone_is_refused_once_that_account_was_unlinked(pool: PgPool) {
    let owner = stored_owner(&pool).await;
    let links = PgSocialIdentities::new(pool.clone());
    let unlinks = PgSocialUnlinks::new(pool.clone());
    let unlinked = identity(1, SocialProvider::Github, "gh-1", &owner);
    let elsewhere = identity(2, SocialProvider::Github, "gh-1", "user-2");
    unlinks.save(&tombstone(1, &unlinked, 1)).await.unwrap();
    unlinks.save(&tombstone(2, &elsewhere, 1)).await.unwrap();
    let guard = LinkGuard::Address("relink@example.com");

    let refused = links.link_if_unchanged(&unlinked, None, guard).await;
    let stored_after_the_refusal = count(&pool, "social_identities").await;
    let another = identity(3, SocialProvider::Github, "gh-2", &owner);
    let linked = links.link_if_unchanged(&another, None, guard).await;

    assert_eq!(refused, Err(SocialIdentityError::Unlinked));
    assert_eq!(stored_after_the_refusal, 0);
    assert_eq!(linked, Ok(true));
    assert_eq!(count(&pool, "social_identity_unlinks").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_guarded_relink_whose_tombstone_table_fails_stores_no_link(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let owner = user(1, "ann@example.com");
    users.save(&owner).await.unwrap();
    let links = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", &owner.id().to_string());
    crate::support::drop_table(&pool, "social_identity_unlinks").await;

    assert_eq!(
        links
            .link_if_unchanged(
                &link,
                Some(&tombstone(1, &link, 1)),
                LinkGuard::Password(owner.password_hash())
            )
            .await,
        Err(SocialIdentityError::Unavailable)
    );
    assert_eq!(count(&pool, "social_identities").await, 0);
}

/// A password reset locks the row of the account and then removes the links. An unlink takes the
/// same row first, so the two cannot wait for each other.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unlink_waits_for_the_change_that_holds_the_account(pool: PgPool) {
    let owner = stored_owner(&pool).await;
    let links = PgSocialIdentities::new(pool.clone());
    let link = identity(1, SocialProvider::Github, "gh-1", &owner);
    links.insert(&link).await.unwrap();
    let mut change = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users FOR UPDATE")
        .execute(&mut *change)
        .await
        .unwrap();
    let record = tombstone(1, &link, 100);

    let (unlinked, ()) = tokio::join!(links.remove_and_record_unlink(&link, &record), async {
        for _ in 0..80 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            if waiting > 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        sqlx::query("DELETE FROM social_identities")
            .execute(&mut *change)
            .await
            .unwrap();
        change.commit().await.unwrap();
    });

    assert_eq!(unlinked, Err(SocialIdentityError::NotFound));
    assert_eq!(count(&pool, "social_identity_unlinks").await, 0);
}
