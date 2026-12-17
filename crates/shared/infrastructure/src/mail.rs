//! Mail: the durable intents in PostgreSQL, the AES-256-GCM payload, the SMTP transport and the
//! renderer with the three templates of the PHP service.

pub mod cipher;
mod mime;
pub mod payload;
pub mod render;
pub mod smtp;
pub mod store;

pub use cipher::{CipherError, PayloadCipher};
pub use render::TemplateRenderer;
pub use smtp::{SmtpEncryption, SmtpSettings, SmtpSetupError, SmtpTransport};
pub use store::{AppendError, MailOutbox, PgMailDeliveryStore};
