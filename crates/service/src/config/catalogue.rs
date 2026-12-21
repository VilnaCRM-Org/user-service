//! The catalogue of the configuration variables.
//!
//! It holds the name, the default and the meaning of each variable, and the macro that declares a
//! group of variables once and derives from the declaration its command-line arguments, its typed
//! settings and its parser.

use super::app::APP;
use super::auth::AUTH;
use super::avatars::AVATARS;
use super::flags::FLAGS;
use super::gateway::GATEWAY;
use super::kafka::KAFKA;
use super::limits::{LIMITS, RATE_LIMITS};
use super::mail::MAIL;
use super::passkey::PASSKEY;
use super::social::SOCIAL;
use super::tokens::TOKENS;
use super::valkey::VALKEY;

/// What a variable holds when the environment does not set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// The variable is optional and holds this text (possibly empty) when it is not set.
    Value(&'static str),
}

/// One variable of the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variable {
    /// Name of the environment variable.
    pub name: &'static str,
    /// What it holds when the environment does not set it.
    pub default: Fallback,
    /// What it means, as in `--help`.
    pub description: &'static str,
}

/// The raw value of a variable as the command line or the environment supplied it.
pub trait Raw {
    /// The raw text of `name`, when the group holds that variable and it is set.
    fn raw(&self, name: &str) -> Option<&str>;
}

/// Declares a group of variables.
///
/// For every line `field: Type = "NAME" "flag", fallback, parser, "description";` the macro writes:
/// an optional-string field of the argument struct bound to the variable (so clap never rejects
/// a value), a typed field of the settings struct, an entry of the catalogue constant and the
/// line of the parser that reads, defaults and validates it. The parser collects the problems of
/// the whole group instead of stopping at the first one.
macro_rules! group {
    (
        $(#[$meta:meta])*
        $args:ident, $settings:ident, $catalogue:ident {
            $( $field:ident : $type:ty = $name:literal $flag:literal, $fallback:expr, $parse:expr, $description:literal; )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Default, clap::Args)]
        pub struct $args {
            $(
                #[doc = $description]
                #[arg(id = $name, long = $flag, value_name = "VALUE", env = $name, hide_env_values = true)]
                pub $field: Option<String>,
            )*
        }

        impl $crate::config::catalogue::Raw for $args {
            fn raw(&self, name: &str) -> Option<&str> {
                match name {
                    $( $name => self.$field.as_deref(), )*
                    _ => None,
                }
            }
        }

        $(#[$meta])*
        #[derive(Debug, Clone)]
        pub struct $settings {
            $(
                #[doc = $description]
                pub $field: $type,
            )*
        }

        impl $settings {
            /// Reads, defaults and validates every variable of the group.
            pub(in crate::config) fn parse(
                collector: &mut $crate::config::read::Collector,
                args: &$args,
            ) -> Option<Self> {
                $( let $field = collector.read(args, $name, $parse); )*
                Some(Self { $( $field: $field?, )* })
            }
        }

        #[doc = concat!("The variables of [`", stringify!($args), "`].")]
        pub const $catalogue: &[$crate::config::catalogue::Variable] = &[
            $( $crate::config::catalogue::Variable {
                name: $name,
                default: $fallback,
                description: $description,
            }, )*
        ];
    };
}

pub(crate) use group;

/// Every group of the catalogue, in the order of the documentation.
pub const GROUPS: &[&[Variable]] = &[
    APP,
    VALKEY,
    AUTH,
    TOKENS,
    SOCIAL,
    PASSKEY,
    AVATARS,
    MAIL,
    KAFKA,
    FLAGS,
    LIMITS,
    RATE_LIMITS,
    GATEWAY,
];

/// The variable of that name, in any group.
#[must_use]
pub fn find(name: &str) -> Option<&'static Variable> {
    GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .find(|variable| variable.name == name)
}

#[cfg(test)]
mod tests;
