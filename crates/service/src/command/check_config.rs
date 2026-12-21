//! `service check-config`: validates the configuration of `serve` without opening a socket or
//! contacting a dependency.

use std::io::{self, Write};
use std::process::ExitCode;

use crate::cli::ServeArgs;
use crate::command::{self, REJECTED};
use crate::config::Config;

/// Prints `configuration OK` and returns 0, or prints one line `<VARIABLE>: <reason>` per problem
/// on standard error and returns 2. A failed write is reported as `error: <message>` with status 1.
pub fn run(args: ServeArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    match report(args, stdout, stderr) {
        Ok(status) => status,
        Err(error) => command::failure(&error, stderr),
    }
}

fn report(args: ServeArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> io::Result<ExitCode> {
    let config = match Config::from_args(args) {
        Ok(config) => config,
        Err(errors) => {
            for problem in errors.problems() {
                writeln!(stderr, "{}: {}", problem.variable, problem.reason)?;
            }
            return Ok(ExitCode::from(REJECTED));
        }
    };
    writeln!(stdout, "configuration OK")?;
    writeln!(stdout, "DATABASE_POOLED: {}", pooling(&config))?;
    Ok(ExitCode::SUCCESS)
}

/// How the pooler setting was decided: the value that the deployment declared, or the guess from
/// the host name and the port of `DATABASE_URL`.
fn pooling(config: &Config) -> String {
    let source = if config.database_pooling.declared.is_some() {
        "declared"
    } else {
        "guessed from DATABASE_URL"
    };
    format!("{} ({source})", config.database_pooling.effective)
}
