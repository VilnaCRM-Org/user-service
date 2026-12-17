//! The subcommands that are declared but not implemented yet fail with a clear error.

use crate::support::{Scratch, stderr};

#[test]
fn an_unimplemented_subcommand_exits_with_a_failure_and_names_itself() {
    let scratch = Scratch::new();

    let output = scratch.run(&["mail-relay"], &[]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "error: `service mail-relay` is not wired yet\n"
    );
}
