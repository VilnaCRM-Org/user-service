//! The subcommands that the architecture lists and a later story implements.

use std::io::Write;
use std::process::ExitCode;

use crate::command;

/// The subcommand exists in the command line and has no implementation yet.
#[derive(Debug, thiserror::Error)]
#[error("`service {command}` is not wired yet")]
pub struct NotWired {
    /// The name of the subcommand as it is typed.
    pub command: &'static str,
}

/// Reports that the subcommand is not wired yet as `error: <message>` and returns the status of a
/// failed command.
pub fn run(command: &'static str, stderr: &mut dyn Write) -> ExitCode {
    command::failure(&NotWired { command }, stderr)
}

#[cfg(test)]
mod tests;
