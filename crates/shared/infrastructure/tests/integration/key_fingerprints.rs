//! The fingerprints of the application keys against PostgreSQL.

use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::key_fingerprints::{KeyStanding, PgKeyFingerprints};
use sqlx::PgPool;

fn fingerprint(digit: char) -> String {
    std::iter::repeat_n(digit, 64).collect()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_first_key_is_recorded_and_known_from_then_on(pool: PgPool) {
    let store = PgKeyFingerprints::new(pool);

    let first = store.settle("jwt", &fingerprint('a'), false).await.unwrap();
    let again = store.settle("jwt", &fingerprint('a'), false).await.unwrap();

    assert_eq!((first, again), (KeyStanding::Known, KeyStanding::Known));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn another_key_is_reported_and_never_recorded(pool: PgPool) {
    let store = PgKeyFingerprints::new(pool);
    store.settle("jwt", &fingerprint('a'), false).await.unwrap();

    let other = store.settle("jwt", &fingerprint('b'), false).await.unwrap();
    let original = store.settle("jwt", &fingerprint('a'), false).await.unwrap();

    assert_eq!(
        (other, original),
        (KeyStanding::Changed, KeyStanding::Known)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_accepted_change_replaces_the_recorded_key(pool: PgPool) {
    let store = PgKeyFingerprints::new(pool);
    store.settle("jwt", &fingerprint('a'), false).await.unwrap();

    let accepted = store.settle("jwt", &fingerprint('b'), true).await.unwrap();
    let again = store.settle("jwt", &fingerprint('b'), true).await.unwrap();
    let old = store.settle("jwt", &fingerprint('a'), false).await.unwrap();

    assert_eq!(
        (accepted, again, old),
        (
            KeyStanding::Replaced,
            KeyStanding::Known,
            KeyStanding::Changed
        )
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn each_key_stands_for_itself(pool: PgPool) {
    let store = PgKeyFingerprints::new(pool);
    store.settle("jwt", &fingerprint('a'), false).await.unwrap();

    let other = store
        .settle("oauth", &fingerprint('b'), false)
        .await
        .unwrap();

    assert_eq!(other, KeyStanding::Known);
}
