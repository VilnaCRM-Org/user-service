use super::*;

#[test]
fn the_key_files_hold_the_embedded_keys() {
    assert_eq!(
        std::fs::read(jwt_private_key_file()).unwrap(),
        JWT_PRIVATE_PEM
    );
    assert_eq!(
        std::fs::read(jwt_public_key_file()).unwrap(),
        JWT_PUBLIC_PEM
    );
}

#[test]
fn the_stranger_is_another_key() {
    assert_ne!(OTHER_PRIVATE_PEM, JWT_PRIVATE_PEM);
}
