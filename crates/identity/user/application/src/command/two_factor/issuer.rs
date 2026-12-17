//! A batch of recovery codes (`RecoveryCodeBatchFactory`): eight codes, shown once, stored hashed.

use std::sync::Arc;

use shared_domain::UuidGenerator;
use user_domain::credential::{HashingFailed, RecoveryCodeHasher};
use user_domain::two_factor::recovery_code::COUNT;
use user_domain::two_factor::{RecoveryCode, RecoveryCodeGenerator};

/// A fresh batch: what the user is shown and what is stored.
#[derive(Clone, PartialEq, Eq)]
pub struct IssuedCodes {
    /// The codes in the clear, `XXXX-XXXX`; they are shown once and never stored.
    pub plain: Vec<String>,
    /// The same codes as the rows that are stored.
    pub hashed: Vec<RecoveryCode>,
}

impl std::fmt::Debug for IssuedCodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedCodes").finish_non_exhaustive()
    }
}

/// Issues batches of recovery codes.
#[derive(Debug, Clone)]
pub struct RecoveryCodeIssuer {
    generator: Arc<dyn RecoveryCodeGenerator>,
    hasher: Arc<dyn RecoveryCodeHasher>,
    ids: Arc<dyn UuidGenerator>,
}

impl RecoveryCodeIssuer {
    /// The issuer over its ports.
    #[must_use]
    pub fn new(
        generator: Arc<dyn RecoveryCodeGenerator>,
        hasher: Arc<dyn RecoveryCodeHasher>,
        ids: Arc<dyn UuidGenerator>,
    ) -> Self {
        Self {
            generator,
            hasher,
            ids,
        }
    }

    /// Eight new codes for `user_id`.
    ///
    /// # Errors
    ///
    /// [`HashingFailed`] when a code cannot be hashed; nothing is returned then.
    pub async fn issue(&self, user_id: &str) -> Result<IssuedCodes, HashingFailed> {
        let mut plain = Vec::with_capacity(COUNT);
        let mut hashed = Vec::with_capacity(COUNT);
        for _ in 0..COUNT {
            let code = self.generator.generate();
            let hash = self.hasher.hash(&code).await?;
            hashed.push(RecoveryCode::new(
                self.ids.generate().to_string(),
                user_id.to_owned(),
                hash,
            ));
            plain.push(code);
        }
        Ok(IssuedCodes { plain, hashed })
    }
}

#[cfg(test)]
mod tests;
