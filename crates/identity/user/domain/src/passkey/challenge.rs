//! The challenge of one WebAuthn ceremony.

use std::time::{Duration, SystemTime};

/// What a ceremony is for; the stored text is the one the PHP service stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PasskeyPurpose {
    /// A visitor creates an account with a passkey.
    SignUp,
    /// A signed-in user adds a passkey.
    Registration,
    /// A user signs in with a passkey.
    Authentication,
}

impl PasskeyPurpose {
    /// The text stored in the `purpose` column.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SignUp => "signup",
            Self::Registration => "registration",
            Self::Authentication => "authentication",
        }
    }

    /// The purpose stored as `text`, or `None` for a text no ceremony writes.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "signup" => Some(Self::SignUp),
            "registration" => Some(Self::Registration),
            "authentication" => Some(Self::Authentication),
            _ => None,
        }
    }
}

/// What a challenge remembers about who the ceremony is for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChallengeContext {
    /// The normalised (trimmed, lower-case) e-mail address.
    pub email: Option<String>,
    /// The initials of a sign-up.
    pub initials: Option<String>,
    /// The name the authenticator shows.
    pub display_name: Option<String>,
    /// The user the ceremony is for, as text.
    pub user_id: Option<String>,
    /// Whether a sign-in keeps the session for the long lifetime.
    pub remember_me: bool,
}

/// A challenge as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyChallenge {
    /// The identifier the client sends back (`challenge_id`).
    pub id: String,
    /// What the ceremony is for.
    pub purpose: PasskeyPurpose,
    /// The random bytes of the challenge, in unpadded base64url.
    pub challenge: String,
    /// The `publicKey` options sent to the client, as JSON.
    pub options: String,
    /// The state of the ceremony that the verifier needs to finish it, as JSON; never sent.
    pub state: String,
    /// When the challenge was issued.
    pub created_at: SystemTime,
    /// When the challenge stops being valid: at this instant it is expired already.
    pub expires_at: SystemTime,
    /// Who the ceremony is for.
    pub context: ChallengeContext,
    /// When the challenge was claimed, if it was.
    pub consumed_at: Option<SystemTime>,
}

impl PasskeyChallenge {
    /// A new unclaimed challenge issued at `created_at` that lives for `ttl`.
    #[must_use]
    pub fn issue(
        id: String,
        purpose: PasskeyPurpose,
        ceremony: crate::passkey::StartedCeremony,
        created_at: SystemTime,
        ttl: Duration,
    ) -> Self {
        Self {
            id,
            purpose,
            challenge: ceremony.challenge,
            options: ceremony.options,
            state: ceremony.state,
            created_at,
            expires_at: created_at.checked_add(ttl).unwrap_or(created_at),
            context: ChallengeContext::default(),
            consumed_at: None,
        }
    }

    /// The challenge for the ceremony of `context`.
    #[must_use]
    pub fn with_context(self, context: ChallengeContext) -> Self {
        Self { context, ..self }
    }

    /// Whether the challenge is expired at `now`: it is, at its expiry and after it.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at
    }

    /// Whether the challenge was claimed already.
    #[must_use]
    pub const fn is_consumed(&self) -> bool {
        self.consumed_at.is_some()
    }
}
