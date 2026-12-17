//! The commands of the user context, each with its handler.

pub mod cancel_email_change;
pub mod complete_two_factor;
pub mod confirm_email_change;
pub mod confirm_password_reset;
pub mod confirm_two_factor;
pub mod confirm_user;
pub mod create_user;
pub mod create_user_batch;
pub mod delete_user;
pub mod disable_two_factor;
pub mod email_change;
pub mod passkey_sign_up;
pub mod refresh_token;
pub mod regenerate_recovery_codes;
pub mod remove_avatar;
pub mod request_password_reset;
pub mod resend_confirmation;
pub mod set_password;
pub mod setup_two_factor;
pub mod sign_in;
pub mod sign_out;
pub mod sign_out_all;
pub mod social_sign_in;
pub mod two_factor;
pub mod update_user;
pub mod upload_avatar;
