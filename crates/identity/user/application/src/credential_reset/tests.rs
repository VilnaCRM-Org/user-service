use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::BoxError;
use user_domain::password_reset::ResetTransaction;
use user_domain::user::User;

use super::{CredentialResetHook, CredentialResetHooks};

struct Named(&'static str);

impl std::fmt::Debug for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

#[async_trait]
impl CredentialResetHook for Named {
    async fn reset(
        &self,
        _transaction: &mut dyn ResetTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        Ok(())
    }
}

#[test]
fn a_new_registry_has_no_hook() {
    assert!(CredentialResetHooks::new().all().is_empty());
    assert!(CredentialResetHooks::default().all().is_empty());
}

#[test]
fn the_hooks_come_back_in_the_order_they_were_registered() {
    let hooks = CredentialResetHooks::new()
        .with(Arc::new(Named("first")))
        .with(Arc::new(Named("second")));

    let names: Vec<String> = hooks.all().iter().map(|hook| format!("{hook:?}")).collect();

    assert_eq!(names, ["first", "second"]);
}
