//! The scopes that the authorization server grants.

/// The text is not a scope that the server grants.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a known scope")]
pub struct UnknownScope {
    /// The rejected text.
    pub value: String,
}

/// A scope: what an access token lets its holder read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// `email`.
    Email,
    /// `profile`.
    Profile,
    /// `users:create`: lets a service token register users through `POST /api/users/batch`, in
    /// addition to the role `ROLE_SERVICE`.
    UsersCreate,
}

impl Scope {
    /// Every scope the server knows (`scopes.available` of the PHP configuration).
    pub const AVAILABLE: [Self; 3] = [Self::Email, Self::Profile, Self::UsersCreate];

    /// The scopes granted when a request names none (`scopes.default` of the PHP configuration).
    pub const DEFAULT: [Self; 1] = [Self::Email];

    /// The name of the scope in requests and in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Profile => "profile",
            Self::UsersCreate => "users:create",
        }
    }

    /// The scope with the name `value`.
    ///
    /// # Errors
    ///
    /// Returns [`UnknownScope`] for any other text.
    pub fn parse(value: &str) -> Result<Self, UnknownScope> {
        Self::AVAILABLE
            .into_iter()
            .find(|scope| scope.as_str() == value)
            .ok_or_else(|| UnknownScope {
                value: value.to_owned(),
            })
    }
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests;
