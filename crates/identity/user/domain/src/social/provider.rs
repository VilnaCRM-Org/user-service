//! The four providers of the service.

/// A social sign-in provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SocialProvider {
    /// GitHub.
    Github,
    /// Google.
    Google,
    /// Facebook.
    Facebook,
    /// Twitter.
    Twitter,
}

impl SocialProvider {
    /// Every provider, in the order in which the PHP service registers them.
    pub const ALL: [Self; 4] = [Self::Github, Self::Google, Self::Facebook, Self::Twitter];

    /// The name in URLs, state payloads and the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Google => "google",
            Self::Facebook => "facebook",
            Self::Twitter => "twitter",
        }
    }

    /// The provider whose name is exactly `name`: the registry of the PHP service is case
    /// sensitive, so `GitHub` is not a provider.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.as_str() == name)
    }

    /// The provider that a client typed: trimmed and lower-cased, as the PHP provider factory does.
    #[must_use]
    pub fn from_input(input: &str) -> Option<Self> {
        Self::parse(&input.trim().to_lowercase())
    }

    /// Whether the provider proves that the e-mail address it returns is verified. Facebook and
    /// Twitter never do, so their address is never trusted for an automatic link.
    #[must_use]
    pub const fn email_always_verified(self) -> bool {
        matches!(self, Self::Github | Self::Google)
    }

    /// Whether the profile needs a second call besides the resource owner call.
    #[must_use]
    pub const fn requires_extra_profile_call(self) -> bool {
        matches!(self, Self::Facebook | Self::Twitter)
    }
}

impl std::fmt::Display for SocialProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests;
