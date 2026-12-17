//! The authenticated caller.

/// The role of every user token, and of a token without a `roles` claim.
pub const ROLE_USER: &str = "ROLE_USER";

/// The role of a service token, which may call the batch endpoints.
pub const ROLE_SERVICE: &str = "ROLE_SERVICE";

/// Who a verified access token stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    subject: String,
    session_id: Option<String>,
    roles: Vec<String>,
}

impl Principal {
    /// A principal with its subject (the `sub` claim, or `client_id`), the session its token is
    /// bound to (`None` for a token without `sid`) and its roles.
    #[must_use]
    pub const fn new(subject: String, session_id: Option<String>, roles: Vec<String>) -> Self {
        Self {
            subject,
            session_id,
            roles,
        }
    }

    /// The user id or the service name.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The session the token is bound to.
    #[must_use]
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// The roles, in the order of the token, without duplicates.
    #[must_use]
    pub fn roles(&self) -> &[String] {
        &self.roles
    }

    /// Whether the principal holds `role`.
    #[must_use]
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|held| held == role)
    }
}

#[cfg(test)]
mod tests;
