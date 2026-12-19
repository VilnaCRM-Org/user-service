//! The normalised identity of a provider account.

/// What every provider returns once its answers are normalised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialProfile {
    /// The identifier of the account at the provider.
    pub provider_id: String,
    /// The e-mail address of the account.
    pub email: String,
    /// The display name; empty when the provider has none.
    pub name: String,
    /// Whether the provider proved that the address is verified. An address that is not verified
    /// is never trusted to find or to link a local account.
    pub email_verified: bool,
}

#[cfg(test)]
mod tests;
