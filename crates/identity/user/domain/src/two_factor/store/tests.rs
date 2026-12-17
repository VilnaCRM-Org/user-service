use shared_domain::{Classified as _, ErrorClass};

use super::TwoFactorStoreError;

#[test]
fn an_unavailable_store_is_transient() {
    assert_eq!(TwoFactorStoreError.class(), ErrorClass::Transient);
    assert_eq!(
        TwoFactorStoreError.to_string(),
        "the two-factor store is unavailable"
    );
}
