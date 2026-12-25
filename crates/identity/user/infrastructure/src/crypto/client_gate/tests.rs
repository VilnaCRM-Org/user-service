use std::sync::Arc;

use user_domain::credential::{HashingFailed, PasswordHasher as _, RecoveryCodeHasher as _};

use super::{ClientGate, RequestWork, admit, note_busy, scoped};
use crate::crypto::{Argon2PasswordHasher, Argon2RecoveryCodeHasher};

fn request(gate: &Arc<ClientGate>, client: &str) -> Arc<RequestWork> {
    RequestWork::new(Arc::clone(gate), Some(client.to_owned()))
}

async fn admitted(work: &Arc<RequestWork>) -> Result<(), HashingFailed> {
    scoped(Arc::clone(work), async { admit() }).await
}

#[tokio::test]
async fn a_request_over_the_cap_of_its_client_is_refused_as_busy() {
    let gate = Arc::new(ClientGate::new(2));
    let (first, second) = (request(&gate, "a"), request(&gate, "a"));
    let third = request(&gate, "a");

    assert_eq!(admitted(&first).await, Ok(()));
    assert_eq!(admitted(&second).await, Ok(()));
    assert_eq!(admitted(&third).await, Err(HashingFailed::busy()));
    assert!(third.refused());
    assert!(!first.refused());
}

#[tokio::test]
async fn one_request_holds_one_place_however_often_it_hashes() {
    let gate = Arc::new(ClientGate::new(1));
    let work = request(&gate, "a");

    for _ in 0..3 {
        assert_eq!(admitted(&work).await, Ok(()));
    }
}

#[tokio::test]
async fn another_client_has_places_of_its_own() {
    let gate = Arc::new(ClientGate::new(1));
    let (first, other) = (request(&gate, "a"), request(&gate, "b"));

    assert_eq!(admitted(&first).await, Ok(()));
    assert_eq!(admitted(&other).await, Ok(()));
    assert_eq!(gate.clients(), 2);
}

#[tokio::test]
async fn the_end_of_a_request_frees_its_place_and_forgets_the_client() {
    let gate = Arc::new(ClientGate::new(1));
    let first = request(&gate, "a");
    assert_eq!(admitted(&first).await, Ok(()));

    drop(first);

    assert_eq!(gate.clients(), 0);
    assert_eq!(admitted(&request(&gate, "a")).await, Ok(()));
}

#[tokio::test]
async fn a_client_that_cannot_be_told_from_others_is_not_capped() {
    let gate = Arc::new(ClientGate::new(1));
    let works = [(); 3].map(|()| RequestWork::new(Arc::clone(&gate), None));

    for work in &works {
        assert_eq!(admitted(work).await, Ok(()));
    }
    assert_eq!(gate.clients(), 0);
}

#[test]
fn work_outside_a_request_is_not_capped() {
    assert_eq!(admit(), Ok(()));
    note_busy();
}

#[tokio::test]
async fn a_busy_queue_marks_the_request() {
    let work = request(&Arc::new(ClientGate::new(1)), "a");

    scoped(Arc::clone(&work), async { note_busy() }).await;

    assert!(work.refused());
}

/// Every hash and every check of the two hashers asks the gate.
#[tokio::test]
async fn every_hash_and_check_over_the_cap_is_refused() {
    let passwords = Argon2PasswordHasher::with_params(8, 1, 1);
    let codes = Argon2RecoveryCodeHasher::with_params(8, 1, 1);
    let hash = passwords.hash("Passw0rd!").await.unwrap();
    let gate = Arc::new(ClientGate::new(0));

    scoped(request(&gate, "a"), async {
        let busy = HashingFailed::busy();
        assert_eq!(passwords.hash("Passw0rd!").await, Err(busy.clone()));
        assert_eq!(
            passwords.verify(&hash, "Passw0rd!").await,
            Err(busy.clone())
        );
        assert_eq!(codes.hash("code").await, Err(busy.clone()));
        assert_eq!(codes.matches("code", &hash).await, Err(busy));
    })
    .await;
}
