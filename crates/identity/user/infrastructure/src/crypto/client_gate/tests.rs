use std::sync::{Arc, LazyLock, mpsc};

use rstest::rstest;
use user_domain::credential::{HashingFailed, PasswordHasher as _, RecoveryCodeHasher as _};

use super::{ClientGate, ClientName, Place, RequestWork, admit, note_busy, scoped};
use crate::crypto::password::{TEST_LIMIT, hash_limiter_for_tests, limiter_for_tests};
use crate::crypto::{Argon2PasswordHasher, Argon2RecoveryCodeHasher};

fn request(gate: &Arc<ClientGate>, client: &str) -> Arc<RequestWork> {
    let client = client.to_owned();
    let name: ClientName = LazyLock::new(Box::new(move || client));
    RequestWork::new(Arc::clone(gate), Some(name))
}

async fn admitted(work: &Arc<RequestWork>) -> Result<Option<Arc<Place>>, HashingFailed> {
    scoped(Arc::clone(work), async { admit() }).await
}

#[tokio::test]
async fn a_request_over_the_cap_of_its_client_is_refused_as_busy() {
    let gate = Arc::new(ClientGate::new(2));
    let (first, second) = (request(&gate, "a"), request(&gate, "a"));
    let third = request(&gate, "a");

    let held = (admitted(&first).await, admitted(&second).await);

    assert!(held.0.is_ok() && held.1.is_ok());
    assert_eq!(admitted(&third).await.unwrap_err(), HashingFailed::busy());
    assert!(third.refused());
    assert!(!first.refused());
}

#[tokio::test]
async fn the_hashes_of_one_request_that_run_at_once_share_a_place() {
    let gate = Arc::new(ClientGate::new(1));
    let work = request(&gate, "a");

    let first = admitted(&work).await.unwrap().unwrap();
    let second = admitted(&work).await.unwrap().unwrap();

    assert!(Arc::ptr_eq(&first, &second));
}

#[tokio::test]
async fn another_client_has_places_of_its_own() {
    let gate = Arc::new(ClientGate::new(1));
    let (first, other) = (request(&gate, "a"), request(&gate, "b"));

    let held = (admitted(&first).await, admitted(&other).await);

    assert!(held.0.is_ok() && held.1.is_ok());
    assert_eq!(gate.clients(), 2);
}

#[tokio::test]
async fn the_end_of_the_last_hash_frees_the_place_while_the_request_goes_on() {
    let gate = Arc::new(ClientGate::new(1));
    let first = request(&gate, "a");
    let held = admitted(&first).await.unwrap();

    drop(held);

    assert_eq!(gate.clients(), 0);
    assert!(admitted(&request(&gate, "a")).await.is_ok());
}

#[tokio::test]
async fn a_request_that_had_a_place_gets_one_again_over_the_cap() {
    let gate = Arc::new(ClientGate::new(1));
    let (first, second) = (request(&gate, "a"), request(&gate, "a"));
    drop(admitted(&first).await.unwrap());
    let taken = admitted(&second).await.unwrap();

    let again = admitted(&first).await.unwrap();

    assert!(taken.is_some() && again.is_some());
    assert!(!first.refused());
    assert!(admitted(&request(&gate, "a")).await.is_err());
    drop((taken, again));
    assert_eq!(gate.clients(), 0);
}

#[tokio::test]
async fn a_client_that_cannot_be_told_from_others_is_not_capped() {
    let gate = Arc::new(ClientGate::new(1));
    let works = [(); 3].map(|()| RequestWork::new(Arc::clone(&gate), None));

    for work in &works {
        assert!(admitted(work).await.unwrap().is_none());
    }
    assert_eq!(gate.clients(), 0);
}

#[test]
fn work_outside_a_request_is_not_capped() {
    assert!(admit().unwrap().is_none());
    note_busy();
}

#[tokio::test]
async fn a_busy_queue_marks_the_request() {
    let work = request(&Arc::new(ClientGate::new(1)), "a");

    scoped(Arc::clone(&work), async { note_busy() }).await;

    assert!(work.refused());
}

/// Every hash and every check of the two hashers asks the gate.
#[rstest]
#[timeout(TEST_LIMIT)]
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

/// Starts `hash` inside a request and drops it while its computation is queued behind a blocked
/// blocking thread: the place of the client stays taken until the computation has run.
async fn dropped_mid_hash<F: Future>(hash: F, takes_a_hash_share: bool) {
    let (release, waiting) = mpsc::channel::<()>();
    let blocker = tokio::task::spawn_blocking(move || waiting.recv());
    let gate = Arc::new(ClientGate::new(1));
    {
        let mut running = std::pin::pin!(scoped(request(&gate, "a"), hash));
        tokio::select! {
            biased;
            _ = &mut running => panic!("the hash cannot end while the thread is blocked"),
            () = std::future::ready(()) => {}
        }
    }
    let while_computing = gate.clients();
    let free = limiter_for_tests().available_permits();
    let free_share = hash_limiter_for_tests().available_permits();

    release.send(()).unwrap();
    blocker.await.unwrap().unwrap();
    // The one blocking thread runs its queue in order.
    tokio::task::spawn_blocking(|| ()).await.unwrap();

    assert_eq!(while_computing, 1);
    assert_eq!(gate.clients(), 0);
    assert!(free < limiter_for_tests().available_permits());
    let held_share = hash_limiter_for_tests()
        .available_permits()
        .saturating_sub(free_share);
    assert_eq!(held_share, usize::from(takes_a_hash_share));
}

#[test]
fn a_hash_whose_request_is_gone_keeps_its_places_until_it_ends() {
    let passwords = Argon2PasswordHasher::with_params(8, 1, 1);
    let codes = Argon2RecoveryCodeHasher::with_params(8, 1, 1);
    let hash = passwords.hash_now("Passw0rd!").unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();

    runtime.block_on(async {
        dropped_mid_hash(passwords.hash("Passw0rd!"), true).await;
        dropped_mid_hash(passwords.verify(&hash, "Passw0rd!"), false).await;
        dropped_mid_hash(codes.hash("code"), false).await;
        dropped_mid_hash(codes.matches("code", &hash), false).await;
    });
}
