//! Limits: the size of a batch and of a GraphQL document, and the in-app rate limiters.
//!
//! The limiters keep the names, defaults and intervals of the PHP service. A limiter is a
//! `*_RATE_LIMIT_MAX_REQUESTS` and a `*_RATE_LIMIT_INTERVAL` variable; the engine of story 2.12
//! consumes [`RateLimitsSettings`].

use super::catalogue::{Fallback, Raw, Variable, group};
use super::read::{self, Collector, RateLimit};

group! {
    /// The arguments of the batch limits.
    LimitsArgs, LimitsSettings, LIMITS {
        user_batch_max_size: u32 = "USER_BATCH_MAX_SIZE" "user-batch-max-size", Fallback::Value("100"), read::int(1..=10_000),
            "Largest number of users in one batch registration";
        user_insert_batch_size: u32 = "USER_INSERT_BATCH_SIZE" "user-insert-batch-size", Fallback::Value("5000"), read::int(1..=100_000),
            "Number of users written to the database in one statement of a batch";
        signup_mail_daily_limit: u32 = "SIGNUP_MAIL_DAILY_LIMIT" "signup-mail-daily-limit", Fallback::Value("200"), read::int(0..=1_000_000),
            "Sign-up mails (confirmation mails, their resends and the mails of address changes) of all clients that one day in UTC may order; 0 is no limit";
        signup_mail_recipient_daily_limit: u32 = "SIGNUP_MAIL_RECIPIENT_DAILY_LIMIT" "signup-mail-recipient-daily-limit", Fallback::Value("5"), read::int(0..=1_000_000),
            "Sign-up mails that one day in UTC may order for one address; 0 is no limit";
        graphql_max_root_mutations: u32 = "GRAPHQL_MAX_ROOT_MUTATIONS" "graphql-max-root-mutations", Fallback::Value("10"), read::int(1..=1_000),
            "Mutations (root fields, aliases and fragments counted) that one GraphQL document may ask for";
        http_max_connections: u32 = "HTTP_MAX_CONNECTIONS" "http-max-connections", Fallback::Value("768"), read::int(1..=1_000_000),
            "Open connections of the API listener; at the cap none is accepted until one closes";
    }
}

/// One in-app limiter: its name and its two variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limiter {
    /// The name of the limiter in lower case, the prefix of its variables.
    pub name: &'static str,
    /// What the limiter allows.
    pub limit: RateLimit,
}

/// The settings of every in-app limiter, in the order of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitsSettings(pub Vec<Limiter>);

impl RateLimitsSettings {
    /// The limit of the limiter of that name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<RateLimit> {
        self.0
            .iter()
            .find(|limiter| limiter.name == name)
            .map(|limiter| limiter.limit)
    }

    /// Reads the two variables of every limiter.
    pub(in crate::config) fn parse(
        collector: &mut Collector,
        args: &RateLimitsArgs,
    ) -> Option<Self> {
        let limiters = RATE_LIMITS
            .chunks(2)
            .zip(LIMITER_NAMES.iter().copied())
            .filter_map(|(pair, name)| limiter(collector, args, name, pair))
            .collect::<Vec<_>>();
        (limiters.len() == LIMITER_NAMES.len()).then_some(Self(limiters))
    }
}

fn limiter(
    collector: &mut Collector,
    args: &RateLimitsArgs,
    name: &'static str,
    pair: &[Variable],
) -> Option<Limiter> {
    let (max, interval) = (pair.first()?, pair.get(1)?);
    let max_requests = collector.read(args, max.name, read::int(1..=1_000_000));
    let interval = collector.read(args, interval.name, read::interval);
    Some(Limiter {
        name,
        limit: RateLimit {
            max_requests: max_requests?,
            interval: interval?,
        },
    })
}

/// The names of the limiters.
pub const LIMITER_NAMES: &[&str] = &[
    "password_reset",
    "password_reset_ip",
    "password_reset_confirm",
    "global_api_anonymous",
    "global_api_authenticated",
    "registration",
    "oauth_social_callback",
    "oauth_social_initiate",
    "oauth_token",
    "signin_ip",
    "signin_email",
    "twofa_verification_user",
    "twofa_verification_ip",
    "twofa_setup",
    "twofa_confirm",
    "twofa_disable",
    "email_confirmation",
    "user_collection",
    "user_update",
    "user_delete",
    "user_avatar",
    "resend_confirmation",
    "resend_confirmation_target",
    "recovery_codes",
    "social_link_start",
    "social_unlink",
    "signout",
    "signout_all",
    "signup_mail_ip",
    "email_change_user",
];

/// The arguments of the in-app limiters.
#[derive(Debug, Clone, Default, clap::Args)]
pub struct RateLimitsArgs {
    /// Requests the `password_reset` limiter allows per interval.
    #[arg(
        long = "password-reset-rate-limit-max-requests",
        value_name = "VALUE",
        env = "PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub password_reset_max_requests: Option<String>,
    /// Interval of the `password_reset` limiter, such as "1 minute".
    #[arg(
        long = "password-reset-rate-limit-interval",
        value_name = "VALUE",
        env = "PASSWORD_RESET_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub password_reset_interval: Option<String>,
    /// Requests the `password_reset_ip` limiter allows per interval.
    #[arg(
        long = "password-reset-ip-rate-limit-max-requests",
        value_name = "VALUE",
        env = "PASSWORD_RESET_IP_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub password_reset_ip_max_requests: Option<String>,
    /// Interval of the `password_reset_ip` limiter, such as "1 minute".
    #[arg(
        long = "password-reset-ip-rate-limit-interval",
        value_name = "VALUE",
        env = "PASSWORD_RESET_IP_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub password_reset_ip_interval: Option<String>,
    /// Requests the `password_reset_confirm` limiter allows per interval.
    #[arg(
        long = "password-reset-confirm-rate-limit-max-requests",
        value_name = "VALUE",
        env = "PASSWORD_RESET_CONFIRM_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub password_reset_confirm_max_requests: Option<String>,
    /// Interval of the `password_reset_confirm` limiter, such as "1 minute".
    #[arg(
        long = "password-reset-confirm-rate-limit-interval",
        value_name = "VALUE",
        env = "PASSWORD_RESET_CONFIRM_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub password_reset_confirm_interval: Option<String>,
    /// Requests the `global_api_anonymous` limiter allows per interval.
    #[arg(
        long = "global-api-anonymous-rate-limit-max-requests",
        value_name = "VALUE",
        env = "GLOBAL_API_ANONYMOUS_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub global_api_anonymous_max_requests: Option<String>,
    /// Interval of the `global_api_anonymous` limiter, such as "1 minute".
    #[arg(
        long = "global-api-anonymous-rate-limit-interval",
        value_name = "VALUE",
        env = "GLOBAL_API_ANONYMOUS_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub global_api_anonymous_interval: Option<String>,
    /// Requests the `global_api_authenticated` limiter allows per interval.
    #[arg(
        long = "global-api-authenticated-rate-limit-max-requests",
        value_name = "VALUE",
        env = "GLOBAL_API_AUTHENTICATED_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub global_api_authenticated_max_requests: Option<String>,
    /// Interval of the `global_api_authenticated` limiter, such as "1 minute".
    #[arg(
        long = "global-api-authenticated-rate-limit-interval",
        value_name = "VALUE",
        env = "GLOBAL_API_AUTHENTICATED_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub global_api_authenticated_interval: Option<String>,
    /// Requests the `registration` limiter allows per interval.
    #[arg(
        long = "registration-rate-limit-max-requests",
        value_name = "VALUE",
        env = "REGISTRATION_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub registration_max_requests: Option<String>,
    /// Interval of the `registration` limiter, such as "1 minute".
    #[arg(
        long = "registration-rate-limit-interval",
        value_name = "VALUE",
        env = "REGISTRATION_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub registration_interval: Option<String>,
    /// Requests the `oauth_social_callback` limiter allows per interval.
    #[arg(
        long = "oauth-social-callback-rate-limit-max-requests",
        value_name = "VALUE",
        env = "OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub oauth_social_callback_max_requests: Option<String>,
    /// Interval of the `oauth_social_callback` limiter, such as "1 minute".
    #[arg(
        long = "oauth-social-callback-rate-limit-interval",
        value_name = "VALUE",
        env = "OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub oauth_social_callback_interval: Option<String>,
    /// Requests the `oauth_social_initiate` limiter allows per interval.
    #[arg(
        long = "oauth-social-initiate-rate-limit-max-requests",
        value_name = "VALUE",
        env = "OAUTH_SOCIAL_INITIATE_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub oauth_social_initiate_max_requests: Option<String>,
    /// Interval of the `oauth_social_initiate` limiter, such as "1 minute".
    #[arg(
        long = "oauth-social-initiate-rate-limit-interval",
        value_name = "VALUE",
        env = "OAUTH_SOCIAL_INITIATE_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub oauth_social_initiate_interval: Option<String>,
    /// Requests the `oauth_token` limiter allows per interval.
    #[arg(
        long = "oauth-token-rate-limit-max-requests",
        value_name = "VALUE",
        env = "OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub oauth_token_max_requests: Option<String>,
    /// Interval of the `oauth_token` limiter, such as "1 minute".
    #[arg(
        long = "oauth-token-rate-limit-interval",
        value_name = "VALUE",
        env = "OAUTH_TOKEN_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub oauth_token_interval: Option<String>,
    /// Requests the `signin_ip` limiter allows per interval.
    #[arg(
        long = "signin-ip-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub signin_ip_max_requests: Option<String>,
    /// Interval of the `signin_ip` limiter, such as "1 minute".
    #[arg(
        long = "signin-ip-rate-limit-interval",
        value_name = "VALUE",
        env = "SIGNIN_IP_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub signin_ip_interval: Option<String>,
    /// Requests the `signin_email` limiter allows per interval.
    #[arg(
        long = "signin-email-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub signin_email_max_requests: Option<String>,
    /// Interval of the `signin_email` limiter, such as "1 minute".
    #[arg(
        long = "signin-email-rate-limit-interval",
        value_name = "VALUE",
        env = "SIGNIN_EMAIL_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub signin_email_interval: Option<String>,
    /// Requests the `twofa_verification_user` limiter allows per interval.
    #[arg(
        long = "twofa-verification-user-rate-limit-max-requests",
        value_name = "VALUE",
        env = "TWOFA_VERIFICATION_USER_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub twofa_verification_user_max_requests: Option<String>,
    /// Interval of the `twofa_verification_user` limiter, such as "1 minute".
    #[arg(
        long = "twofa-verification-user-rate-limit-interval",
        value_name = "VALUE",
        env = "TWOFA_VERIFICATION_USER_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub twofa_verification_user_interval: Option<String>,
    /// Requests the `twofa_verification_ip` limiter allows per interval.
    #[arg(
        long = "twofa-verification-ip-rate-limit-max-requests",
        value_name = "VALUE",
        env = "TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub twofa_verification_ip_max_requests: Option<String>,
    /// Interval of the `twofa_verification_ip` limiter, such as "1 minute".
    #[arg(
        long = "twofa-verification-ip-rate-limit-interval",
        value_name = "VALUE",
        env = "TWOFA_VERIFICATION_IP_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub twofa_verification_ip_interval: Option<String>,
    /// Requests the `twofa_setup` limiter allows per interval.
    #[arg(
        long = "twofa-setup-rate-limit-max-requests",
        value_name = "VALUE",
        env = "TWOFA_SETUP_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub twofa_setup_max_requests: Option<String>,
    /// Interval of the `twofa_setup` limiter, such as "1 minute".
    #[arg(
        long = "twofa-setup-rate-limit-interval",
        value_name = "VALUE",
        env = "TWOFA_SETUP_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub twofa_setup_interval: Option<String>,
    /// Requests the `twofa_confirm` limiter allows per interval.
    #[arg(
        long = "twofa-confirm-rate-limit-max-requests",
        value_name = "VALUE",
        env = "TWOFA_CONFIRM_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub twofa_confirm_max_requests: Option<String>,
    /// Interval of the `twofa_confirm` limiter, such as "1 minute".
    #[arg(
        long = "twofa-confirm-rate-limit-interval",
        value_name = "VALUE",
        env = "TWOFA_CONFIRM_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub twofa_confirm_interval: Option<String>,
    /// Requests the `twofa_disable` limiter allows per interval.
    #[arg(
        long = "twofa-disable-rate-limit-max-requests",
        value_name = "VALUE",
        env = "TWOFA_DISABLE_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub twofa_disable_max_requests: Option<String>,
    /// Interval of the `twofa_disable` limiter, such as "1 minute".
    #[arg(
        long = "twofa-disable-rate-limit-interval",
        value_name = "VALUE",
        env = "TWOFA_DISABLE_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub twofa_disable_interval: Option<String>,
    /// Requests the `email_confirmation` limiter allows per interval.
    #[arg(
        long = "email-confirmation-rate-limit-max-requests",
        value_name = "VALUE",
        env = "EMAIL_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub email_confirmation_max_requests: Option<String>,
    /// Interval of the `email_confirmation` limiter, such as "1 minute".
    #[arg(
        long = "email-confirmation-rate-limit-interval",
        value_name = "VALUE",
        env = "EMAIL_CONFIRMATION_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub email_confirmation_interval: Option<String>,
    /// Requests the `user_collection` limiter allows per interval.
    #[arg(
        long = "user-collection-rate-limit-max-requests",
        value_name = "VALUE",
        env = "USER_COLLECTION_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub user_collection_max_requests: Option<String>,
    /// Interval of the `user_collection` limiter, such as "1 minute".
    #[arg(
        long = "user-collection-rate-limit-interval",
        value_name = "VALUE",
        env = "USER_COLLECTION_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub user_collection_interval: Option<String>,
    /// Requests the `user_update` limiter allows per interval.
    #[arg(
        long = "user-update-rate-limit-max-requests",
        value_name = "VALUE",
        env = "USER_UPDATE_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub user_update_max_requests: Option<String>,
    /// Interval of the `user_update` limiter, such as "1 minute".
    #[arg(
        long = "user-update-rate-limit-interval",
        value_name = "VALUE",
        env = "USER_UPDATE_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub user_update_interval: Option<String>,
    /// Requests the `user_delete` limiter allows per interval.
    #[arg(
        long = "user-delete-rate-limit-max-requests",
        value_name = "VALUE",
        env = "USER_DELETE_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub user_delete_max_requests: Option<String>,
    /// Interval of the `user_delete` limiter, such as "1 minute".
    #[arg(
        long = "user-delete-rate-limit-interval",
        value_name = "VALUE",
        env = "USER_DELETE_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub user_delete_interval: Option<String>,
    /// Requests the `user_avatar` limiter allows per interval.
    #[arg(
        long = "user-avatar-rate-limit-max-requests",
        value_name = "VALUE",
        env = "USER_AVATAR_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub user_avatar_max_requests: Option<String>,
    /// Interval of the `user_avatar` limiter, such as "1 minute".
    #[arg(
        long = "user-avatar-rate-limit-interval",
        value_name = "VALUE",
        env = "USER_AVATAR_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub user_avatar_interval: Option<String>,
    /// Requests the `resend_confirmation` limiter allows per interval.
    #[arg(
        long = "resend-confirmation-rate-limit-max-requests",
        value_name = "VALUE",
        env = "RESEND_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub resend_confirmation_max_requests: Option<String>,
    /// Interval of the `resend_confirmation` limiter, such as "1 minute".
    #[arg(
        long = "resend-confirmation-rate-limit-interval",
        value_name = "VALUE",
        env = "RESEND_CONFIRMATION_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub resend_confirmation_interval: Option<String>,
    /// Requests the `resend_confirmation_target` limiter allows per interval.
    #[arg(
        long = "resend-confirmation-target-rate-limit-max-requests",
        value_name = "VALUE",
        env = "RESEND_CONFIRMATION_TARGET_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub resend_confirmation_target_max_requests: Option<String>,
    /// Interval of the `resend_confirmation_target` limiter, such as "1 minute".
    #[arg(
        long = "resend-confirmation-target-rate-limit-interval",
        value_name = "VALUE",
        env = "RESEND_CONFIRMATION_TARGET_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub resend_confirmation_target_interval: Option<String>,
    /// Requests the `recovery_codes` limiter allows per interval.
    #[arg(
        long = "recovery-codes-rate-limit-max-requests",
        value_name = "VALUE",
        env = "RECOVERY_CODES_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub recovery_codes_max_requests: Option<String>,
    /// Interval of the `recovery_codes` limiter, such as "1 minute".
    #[arg(
        long = "recovery-codes-rate-limit-interval",
        value_name = "VALUE",
        env = "RECOVERY_CODES_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub recovery_codes_interval: Option<String>,
    /// Requests the `social_link_start` limiter allows per interval.
    #[arg(
        long = "social-link-start-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SOCIAL_LINK_START_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub social_link_start_max_requests: Option<String>,
    /// Interval of the `social_link_start` limiter, such as "1 minute".
    #[arg(
        long = "social-link-start-rate-limit-interval",
        value_name = "VALUE",
        env = "SOCIAL_LINK_START_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub social_link_start_interval: Option<String>,
    /// Requests the `social_unlink` limiter allows per interval.
    #[arg(
        long = "social-unlink-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SOCIAL_UNLINK_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub social_unlink_max_requests: Option<String>,
    /// Interval of the `social_unlink` limiter, such as "1 minute".
    #[arg(
        long = "social-unlink-rate-limit-interval",
        value_name = "VALUE",
        env = "SOCIAL_UNLINK_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub social_unlink_interval: Option<String>,
    /// Requests the `signout` limiter allows per interval.
    #[arg(
        long = "signout-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SIGNOUT_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub signout_max_requests: Option<String>,
    /// Interval of the `signout` limiter, such as "1 minute".
    #[arg(
        long = "signout-rate-limit-interval",
        value_name = "VALUE",
        env = "SIGNOUT_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub signout_interval: Option<String>,
    /// Requests the `signout_all` limiter allows per interval.
    #[arg(
        long = "signout-all-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SIGNOUT_ALL_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub signout_all_max_requests: Option<String>,
    /// Interval of the `signout_all` limiter, such as "1 minute".
    #[arg(
        long = "signout-all-rate-limit-interval",
        value_name = "VALUE",
        env = "SIGNOUT_ALL_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub signout_all_interval: Option<String>,
    /// Requests the `signup_mail_ip` limiter allows per interval.
    #[arg(
        long = "signup-mail-ip-rate-limit-max-requests",
        value_name = "VALUE",
        env = "SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub signup_mail_ip_max_requests: Option<String>,
    /// Interval of the `signup_mail_ip` limiter, such as "1 day".
    #[arg(
        long = "signup-mail-ip-rate-limit-interval",
        value_name = "VALUE",
        env = "SIGNUP_MAIL_IP_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub signup_mail_ip_interval: Option<String>,
    /// Requests the `email_change_user` limiter allows per interval.
    #[arg(
        long = "email-change-user-rate-limit-max-requests",
        value_name = "VALUE",
        env = "EMAIL_CHANGE_USER_RATE_LIMIT_MAX_REQUESTS",
        hide_env_values = true
    )]
    pub email_change_user_max_requests: Option<String>,
    /// Interval of the `email_change_user` limiter, such as "1 day".
    #[arg(
        long = "email-change-user-rate-limit-interval",
        value_name = "VALUE",
        env = "EMAIL_CHANGE_USER_RATE_LIMIT_INTERVAL",
        hide_env_values = true
    )]
    pub email_change_user_interval: Option<String>,
}

/// How to read a variable of a limiter from the arguments.
type Accessor = fn(&RateLimitsArgs) -> Option<&str>;

/// The accessor of every variable of a limiter.
const ACCESSORS: &[(&str, Accessor)] = &[
    ("PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.password_reset_max_requests.as_deref()
    }),
    ("PASSWORD_RESET_RATE_LIMIT_INTERVAL", |args| {
        args.password_reset_interval.as_deref()
    }),
    ("PASSWORD_RESET_IP_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.password_reset_ip_max_requests.as_deref()
    }),
    ("PASSWORD_RESET_IP_RATE_LIMIT_INTERVAL", |args| {
        args.password_reset_ip_interval.as_deref()
    }),
    ("PASSWORD_RESET_CONFIRM_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.password_reset_confirm_max_requests.as_deref()
    }),
    ("PASSWORD_RESET_CONFIRM_RATE_LIMIT_INTERVAL", |args| {
        args.password_reset_confirm_interval.as_deref()
    }),
    ("GLOBAL_API_ANONYMOUS_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.global_api_anonymous_max_requests.as_deref()
    }),
    ("GLOBAL_API_ANONYMOUS_RATE_LIMIT_INTERVAL", |args| {
        args.global_api_anonymous_interval.as_deref()
    }),
    ("GLOBAL_API_AUTHENTICATED_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.global_api_authenticated_max_requests.as_deref()
    }),
    ("GLOBAL_API_AUTHENTICATED_RATE_LIMIT_INTERVAL", |args| {
        args.global_api_authenticated_interval.as_deref()
    }),
    ("REGISTRATION_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.registration_max_requests.as_deref()
    }),
    ("REGISTRATION_RATE_LIMIT_INTERVAL", |args| {
        args.registration_interval.as_deref()
    }),
    ("OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.oauth_social_callback_max_requests.as_deref()
    }),
    ("OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_INTERVAL", |args| {
        args.oauth_social_callback_interval.as_deref()
    }),
    ("OAUTH_SOCIAL_INITIATE_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.oauth_social_initiate_max_requests.as_deref()
    }),
    ("OAUTH_SOCIAL_INITIATE_RATE_LIMIT_INTERVAL", |args| {
        args.oauth_social_initiate_interval.as_deref()
    }),
    ("OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.oauth_token_max_requests.as_deref()
    }),
    ("OAUTH_TOKEN_RATE_LIMIT_INTERVAL", |args| {
        args.oauth_token_interval.as_deref()
    }),
    ("SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.signin_ip_max_requests.as_deref()
    }),
    ("SIGNIN_IP_RATE_LIMIT_INTERVAL", |args| {
        args.signin_ip_interval.as_deref()
    }),
    ("SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.signin_email_max_requests.as_deref()
    }),
    ("SIGNIN_EMAIL_RATE_LIMIT_INTERVAL", |args| {
        args.signin_email_interval.as_deref()
    }),
    ("TWOFA_VERIFICATION_USER_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.twofa_verification_user_max_requests.as_deref()
    }),
    ("TWOFA_VERIFICATION_USER_RATE_LIMIT_INTERVAL", |args| {
        args.twofa_verification_user_interval.as_deref()
    }),
    ("TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.twofa_verification_ip_max_requests.as_deref()
    }),
    ("TWOFA_VERIFICATION_IP_RATE_LIMIT_INTERVAL", |args| {
        args.twofa_verification_ip_interval.as_deref()
    }),
    ("TWOFA_SETUP_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.twofa_setup_max_requests.as_deref()
    }),
    ("TWOFA_SETUP_RATE_LIMIT_INTERVAL", |args| {
        args.twofa_setup_interval.as_deref()
    }),
    ("TWOFA_CONFIRM_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.twofa_confirm_max_requests.as_deref()
    }),
    ("TWOFA_CONFIRM_RATE_LIMIT_INTERVAL", |args| {
        args.twofa_confirm_interval.as_deref()
    }),
    ("TWOFA_DISABLE_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.twofa_disable_max_requests.as_deref()
    }),
    ("TWOFA_DISABLE_RATE_LIMIT_INTERVAL", |args| {
        args.twofa_disable_interval.as_deref()
    }),
    ("EMAIL_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.email_confirmation_max_requests.as_deref()
    }),
    ("EMAIL_CONFIRMATION_RATE_LIMIT_INTERVAL", |args| {
        args.email_confirmation_interval.as_deref()
    }),
    ("USER_COLLECTION_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.user_collection_max_requests.as_deref()
    }),
    ("USER_COLLECTION_RATE_LIMIT_INTERVAL", |args| {
        args.user_collection_interval.as_deref()
    }),
    ("USER_UPDATE_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.user_update_max_requests.as_deref()
    }),
    ("USER_UPDATE_RATE_LIMIT_INTERVAL", |args| {
        args.user_update_interval.as_deref()
    }),
    ("USER_DELETE_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.user_delete_max_requests.as_deref()
    }),
    ("USER_DELETE_RATE_LIMIT_INTERVAL", |args| {
        args.user_delete_interval.as_deref()
    }),
    ("USER_AVATAR_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.user_avatar_max_requests.as_deref()
    }),
    ("USER_AVATAR_RATE_LIMIT_INTERVAL", |args| {
        args.user_avatar_interval.as_deref()
    }),
    ("RESEND_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.resend_confirmation_max_requests.as_deref()
    }),
    ("RESEND_CONFIRMATION_RATE_LIMIT_INTERVAL", |args| {
        args.resend_confirmation_interval.as_deref()
    }),
    (
        "RESEND_CONFIRMATION_TARGET_RATE_LIMIT_MAX_REQUESTS",
        |args| args.resend_confirmation_target_max_requests.as_deref(),
    ),
    ("RESEND_CONFIRMATION_TARGET_RATE_LIMIT_INTERVAL", |args| {
        args.resend_confirmation_target_interval.as_deref()
    }),
    ("RECOVERY_CODES_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.recovery_codes_max_requests.as_deref()
    }),
    ("RECOVERY_CODES_RATE_LIMIT_INTERVAL", |args| {
        args.recovery_codes_interval.as_deref()
    }),
    ("SOCIAL_LINK_START_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.social_link_start_max_requests.as_deref()
    }),
    ("SOCIAL_LINK_START_RATE_LIMIT_INTERVAL", |args| {
        args.social_link_start_interval.as_deref()
    }),
    ("SOCIAL_UNLINK_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.social_unlink_max_requests.as_deref()
    }),
    ("SOCIAL_UNLINK_RATE_LIMIT_INTERVAL", |args| {
        args.social_unlink_interval.as_deref()
    }),
    ("SIGNOUT_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.signout_max_requests.as_deref()
    }),
    ("SIGNOUT_RATE_LIMIT_INTERVAL", |args| {
        args.signout_interval.as_deref()
    }),
    ("SIGNOUT_ALL_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.signout_all_max_requests.as_deref()
    }),
    ("SIGNOUT_ALL_RATE_LIMIT_INTERVAL", |args| {
        args.signout_all_interval.as_deref()
    }),
    ("SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.signup_mail_ip_max_requests.as_deref()
    }),
    ("SIGNUP_MAIL_IP_RATE_LIMIT_INTERVAL", |args| {
        args.signup_mail_ip_interval.as_deref()
    }),
    ("EMAIL_CHANGE_USER_RATE_LIMIT_MAX_REQUESTS", |args| {
        args.email_change_user_max_requests.as_deref()
    }),
    ("EMAIL_CHANGE_USER_RATE_LIMIT_INTERVAL", |args| {
        args.email_change_user_interval.as_deref()
    }),
];

impl Raw for RateLimitsArgs {
    fn raw(&self, name: &str) -> Option<&str> {
        ACCESSORS
            .iter()
            .find(|(variable, _)| *variable == name)
            .and_then(|(_, accessor)| accessor(self))
    }
}

/// The variables of [`RateLimitsArgs`].
pub const RATE_LIMITS: &[Variable] = &[
    Variable {
        name: "PASSWORD_RESET_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Requests the password_reset limiter allows per interval",
    },
    Variable {
        name: "PASSWORD_RESET_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 hour"),
        description: "Interval of the password_reset limiter, such as \"1 minute\"",
    },
    Variable {
        name: "PASSWORD_RESET_IP_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the password_reset_ip limiter allows per interval",
    },
    Variable {
        name: "PASSWORD_RESET_IP_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 hour"),
        description: "Interval of the password_reset_ip limiter, such as \"1 minute\"",
    },
    Variable {
        name: "PASSWORD_RESET_CONFIRM_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the password_reset_confirm limiter allows per interval",
    },
    Variable {
        name: "PASSWORD_RESET_CONFIRM_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the password_reset_confirm limiter, such as \"1 minute\"",
    },
    Variable {
        name: "GLOBAL_API_ANONYMOUS_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("100"),
        description: "Requests the global_api_anonymous limiter allows per interval",
    },
    Variable {
        name: "GLOBAL_API_ANONYMOUS_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the global_api_anonymous limiter, such as \"1 minute\"",
    },
    Variable {
        name: "GLOBAL_API_AUTHENTICATED_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("300"),
        description: "Requests the global_api_authenticated limiter allows per interval",
    },
    Variable {
        name: "GLOBAL_API_AUTHENTICATED_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the global_api_authenticated limiter, such as \"1 minute\"",
    },
    Variable {
        name: "REGISTRATION_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the registration limiter allows per interval",
    },
    Variable {
        name: "REGISTRATION_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the registration limiter, such as \"1 minute\"",
    },
    Variable {
        name: "OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the oauth_social_callback limiter allows per interval",
    },
    Variable {
        name: "OAUTH_SOCIAL_CALLBACK_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the oauth_social_callback limiter, such as \"1 minute\"",
    },
    Variable {
        name: "OAUTH_SOCIAL_INITIATE_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the oauth_social_initiate limiter allows per interval",
    },
    Variable {
        name: "OAUTH_SOCIAL_INITIATE_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the oauth_social_initiate limiter, such as \"1 minute\"",
    },
    Variable {
        name: "OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the oauth_token limiter allows per interval",
    },
    Variable {
        name: "OAUTH_TOKEN_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the oauth_token limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the signin_ip limiter allows per interval",
    },
    Variable {
        name: "SIGNIN_IP_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the signin_ip limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the signin_email limiter allows per interval",
    },
    Variable {
        name: "SIGNIN_EMAIL_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the signin_email limiter, such as \"1 minute\"",
    },
    Variable {
        name: "TWOFA_VERIFICATION_USER_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the twofa_verification_user limiter allows per interval",
    },
    Variable {
        name: "TWOFA_VERIFICATION_USER_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the twofa_verification_user limiter, such as \"1 minute\"",
    },
    Variable {
        name: "TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the twofa_verification_ip limiter allows per interval",
    },
    Variable {
        name: "TWOFA_VERIFICATION_IP_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the twofa_verification_ip limiter, such as \"1 minute\"",
    },
    Variable {
        name: "TWOFA_SETUP_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the twofa_setup limiter allows per interval",
    },
    Variable {
        name: "TWOFA_SETUP_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the twofa_setup limiter, such as \"1 minute\"",
    },
    Variable {
        name: "TWOFA_CONFIRM_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the twofa_confirm limiter allows per interval",
    },
    Variable {
        name: "TWOFA_CONFIRM_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the twofa_confirm limiter, such as \"1 minute\"",
    },
    Variable {
        name: "TWOFA_DISABLE_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Requests the twofa_disable limiter allows per interval",
    },
    Variable {
        name: "TWOFA_DISABLE_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the twofa_disable limiter, such as \"1 minute\"",
    },
    Variable {
        name: "EMAIL_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the email_confirmation limiter allows per interval",
    },
    Variable {
        name: "EMAIL_CONFIRMATION_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the email_confirmation limiter, such as \"1 minute\"",
    },
    Variable {
        name: "USER_COLLECTION_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("30"),
        description: "Requests the user_collection limiter allows per interval",
    },
    Variable {
        name: "USER_COLLECTION_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the user_collection limiter, such as \"1 minute\"",
    },
    Variable {
        name: "USER_UPDATE_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the user_update limiter allows per interval",
    },
    Variable {
        name: "USER_UPDATE_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the user_update limiter, such as \"1 minute\"",
    },
    Variable {
        name: "USER_DELETE_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Requests the user_delete limiter allows per interval",
    },
    Variable {
        name: "USER_DELETE_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the user_delete limiter, such as \"1 minute\"",
    },
    Variable {
        name: "USER_AVATAR_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the user_avatar limiter allows per interval",
    },
    Variable {
        name: "USER_AVATAR_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the user_avatar limiter, such as \"1 minute\"",
    },
    Variable {
        name: "RESEND_CONFIRMATION_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Requests the resend_confirmation limiter allows per interval",
    },
    Variable {
        name: "RESEND_CONFIRMATION_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the resend_confirmation limiter, such as \"1 minute\"",
    },
    Variable {
        name: "RESEND_CONFIRMATION_TARGET_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Requests the resend_confirmation_target limiter allows per interval",
    },
    Variable {
        name: "RESEND_CONFIRMATION_TARGET_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the resend_confirmation_target limiter, such as \"1 minute\"",
    },
    Variable {
        name: "RECOVERY_CODES_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Requests the recovery_codes limiter allows per interval",
    },
    Variable {
        name: "RECOVERY_CODES_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the recovery_codes limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SOCIAL_LINK_START_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the social_link_start limiter allows per interval",
    },
    Variable {
        name: "SOCIAL_LINK_START_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the social_link_start limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SOCIAL_UNLINK_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the social_unlink limiter allows per interval",
    },
    Variable {
        name: "SOCIAL_UNLINK_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the social_unlink limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SIGNOUT_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("10"),
        description: "Requests the signout limiter allows per interval",
    },
    Variable {
        name: "SIGNOUT_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the signout limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SIGNOUT_ALL_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("5"),
        description: "Requests the signout_all limiter allows per interval",
    },
    Variable {
        name: "SIGNOUT_ALL_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 minute"),
        description: "Interval of the signout_all limiter, such as \"1 minute\"",
    },
    Variable {
        name: "SIGNUP_MAIL_IP_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("20"),
        description: "Requests for a sign-up mail that the signup_mail_ip limiter allows one client per interval",
    },
    Variable {
        name: "SIGNUP_MAIL_IP_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 day"),
        description: "Interval of the signup_mail_ip limiter, such as \"1 day\"",
    },
    Variable {
        name: "EMAIL_CHANGE_USER_RATE_LIMIT_MAX_REQUESTS",
        default: Fallback::Value("3"),
        description: "Address changes that the email_change_user limiter allows one account per interval",
    },
    Variable {
        name: "EMAIL_CHANGE_USER_RATE_LIMIT_INTERVAL",
        default: Fallback::Value("1 day"),
        description: "Interval of the email_change_user limiter, such as \"1 day\"",
    },
];
