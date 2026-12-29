//! The 29 limiters of the PHP service and the daily limiters of the sign-up mails of a client and of
//! the address changes of an account: their names and the prefixes of their variables.
//!
//! `<prefix>_RATE_LIMIT_MAX_REQUESTS` is the capacity and the refill per interval, and
//! `<prefix>_RATE_LIMIT_INTERVAL` the interval. `refresh_token` has no variables of its own: like
//! PHP it reads those of `oauth_token`.

/// One limiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimiterDef {
    /// The name of the limiter (`signin_ip`, ...).
    pub name: &'static str,
    /// The upper-case prefix of its variables.
    pub variable_prefix: &'static str,
}

impl LimiterDef {
    /// The name of the variable that holds the capacity.
    #[must_use]
    pub fn max_requests_variable(&self) -> String {
        format!("{}_RATE_LIMIT_MAX_REQUESTS", self.variable_prefix)
    }

    /// The name of the variable that holds the interval.
    #[must_use]
    pub fn interval_variable(&self) -> String {
        format!("{}_RATE_LIMIT_INTERVAL", self.variable_prefix)
    }
}

const fn limiter(name: &'static str, variable_prefix: &'static str) -> LimiterDef {
    LimiterDef {
        name,
        variable_prefix,
    }
}

/// The limiter of the requests of one client that order a sign-up mail, which PHP did not have.
pub const SIGNUP_MAIL_IP: &str = "signup_mail_ip";

/// The limiter of the address changes that one account asks for, which PHP did not have.
pub const EMAIL_CHANGE_USER: &str = "email_change_user";

/// Every limiter, in the order of `config/packages/rate_limiter.yaml` of the PHP service, then the
/// ones that this service added.
pub const LIMITERS: [LimiterDef; 31] = [
    limiter("global_api_anonymous", "GLOBAL_API_ANONYMOUS"),
    limiter("global_api_authenticated", "GLOBAL_API_AUTHENTICATED"),
    limiter("registration", "REGISTRATION"),
    limiter("oauth_token", "OAUTH_TOKEN"),
    limiter("refresh_token", "OAUTH_TOKEN"),
    limiter("signin_ip", "SIGNIN_IP"),
    limiter("signin_email", "SIGNIN_EMAIL"),
    limiter("twofa_verification_user", "TWOFA_VERIFICATION_USER"),
    limiter("twofa_verification_ip", "TWOFA_VERIFICATION_IP"),
    limiter("twofa_setup", "TWOFA_SETUP"),
    limiter("twofa_confirm", "TWOFA_CONFIRM"),
    limiter("twofa_disable", "TWOFA_DISABLE"),
    limiter("email_confirmation", "EMAIL_CONFIRMATION"),
    limiter("user_collection", "USER_COLLECTION"),
    limiter("user_update", "USER_UPDATE"),
    limiter("user_avatar", "USER_AVATAR"),
    limiter("user_delete", "USER_DELETE"),
    limiter("resend_confirmation", "RESEND_CONFIRMATION"),
    limiter("resend_confirmation_target", "RESEND_CONFIRMATION_TARGET"),
    limiter("password_reset", "PASSWORD_RESET"),
    limiter("password_reset_ip", "PASSWORD_RESET_IP"),
    limiter("password_reset_confirm", "PASSWORD_RESET_CONFIRM"),
    limiter("recovery_codes", "RECOVERY_CODES"),
    limiter("signout", "SIGNOUT"),
    limiter("signout_all", "SIGNOUT_ALL"),
    limiter("oauth_social_initiate", "OAUTH_SOCIAL_INITIATE"),
    limiter("oauth_social_callback", "OAUTH_SOCIAL_CALLBACK"),
    limiter("social_link_start", "SOCIAL_LINK_START"),
    limiter("social_unlink", "SOCIAL_UNLINK"),
    limiter(SIGNUP_MAIL_IP, "SIGNUP_MAIL_IP"),
    limiter(EMAIL_CHANGE_USER, "EMAIL_CHANGE_USER"),
];

/// The limiter of that name.
#[must_use]
pub fn find(name: &str) -> Option<&'static LimiterDef> {
    LIMITERS.iter().find(|limiter| limiter.name == name)
}

#[cfg(test)]
mod tests;
