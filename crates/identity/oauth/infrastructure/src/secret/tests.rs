use oauth_domain::secret::{ClientSecretHash, ClientSecretHasher as _};

use super::Sha256ClientSecrets;

const SECRET: &str = "8897b24436ac63e457fbd7d0bd5b678686c0cb214ef92fa9e8464fc7";

#[test]
fn the_digest_is_the_sha256_of_the_secret() {
    // `printf abc | sha256sum`
    assert_eq!(
        Sha256ClientSecrets::new().hash("abc").as_str(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn the_stored_form_is_never_the_secret() {
    let hash = Sha256ClientSecrets::new().hash(SECRET);

    assert_ne!(hash.as_str(), SECRET);
    assert!(ClientSecretHash::parse(hash.as_str()).is_ok());
}

#[test]
fn the_secret_matches_its_digest_and_nothing_else_does() {
    let hasher = Sha256ClientSecrets::new();
    let stored = hasher.hash(SECRET);

    assert!(hasher.matches(SECRET, &stored));
    assert!(!hasher.matches("another", &stored));
    assert!(!hasher.matches("", &stored));
    assert!(!hasher.matches(stored.as_str(), &stored));
}
