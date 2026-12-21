//! Localisation: the JSON catalogues converted from the PHP translations and the formatter of
//! their messages.

pub mod catalogue;
pub mod message;

pub use catalogue::{CatalogueLoadError, CatalogueTranslator};
pub use message::{Message, MessageSyntaxError};
