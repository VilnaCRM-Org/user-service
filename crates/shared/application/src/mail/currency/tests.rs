use std::sync::Arc;

use shared_domain::port::mail::{CurrencyCheck, CurrencyError, TokenKind, TokenReference};

use super::CurrencyRegistry;

#[derive(Debug)]
struct Answer(Result<bool, CurrencyError>);

#[async_trait::async_trait]
impl CurrencyCheck for Answer {
    async fn is_current(&self, _token: &TokenReference) -> Result<bool, CurrencyError> {
        self.0
    }
}

fn token(kind: TokenKind) -> TokenReference {
    TokenReference {
        kind,
        hash: "ab".repeat(32),
    }
}

#[tokio::test]
async fn a_token_goes_to_the_check_of_its_kind() {
    let registry = CurrencyRegistry::new()
        .with(TokenKind::Confirmation, Arc::new(Answer(Ok(true))))
        .with(TokenKind::PasswordReset, Arc::new(Answer(Ok(false))))
        .with(
            TokenKind::EmailChangeConfirm,
            Arc::new(Answer(Err(CurrencyError::Store))),
        );

    assert_eq!(
        registry.is_current(&token(TokenKind::Confirmation)).await,
        Ok(true)
    );
    assert_eq!(
        registry.is_current(&token(TokenKind::PasswordReset)).await,
        Ok(false)
    );
    assert_eq!(
        registry
            .is_current(&token(TokenKind::EmailChangeConfirm))
            .await,
        Err(CurrencyError::Store)
    );
}

#[tokio::test]
async fn a_kind_without_a_check_is_never_current() {
    let registry = CurrencyRegistry::new();

    assert_eq!(
        registry
            .is_current(&token(TokenKind::EmailChangeCancel))
            .await,
        Err(CurrencyError::Unregistered)
    );
}
