#!/usr/bin/env python3
"""Fail on a `src/**/tests.rs` that no module declares: cargo never compiles it, so its tests never run.

Usage: check-test-modules.py [<root>]
The declaration is a `mod tests;` line in the file that owns the directory: `<directory>.rs`, `<directory>/mod.rs`,
or `lib.rs` or `main.rs` for a `tests.rs` beside them.
Exit status: 0 every file is declared; 1 one is not.
"""

import os
import pathlib
import re
import sys

DECLARATION = re.compile(r"^\s*(?:pub(?:\([a-z: ]+\))?\s+)?mod\s+tests\s*;", re.MULTILINE)
SKIPPED = frozenset({"target", ".git", "node_modules"})


def owners(tests):
    directory = tests.parent
    return (
        directory.with_name(f"{directory.name}.rs"),
        directory / "mod.rs",
        directory / "lib.rs",
        directory / "main.rs",
    )


def declares(path):
    return path.is_file() and DECLARATION.search(path.read_text(encoding="utf-8")) is not None


def undeclared(root):
    """The paths, relative to `root`, of the test files of a source tree that nothing declares."""
    found = []
    for directory, directories, files in os.walk(root):
        directories[:] = [name for name in directories if name not in SKIPPED]
        tests = pathlib.Path(directory) / "tests.rs"
        if "tests.rs" in files and "src" in tests.relative_to(root).parts and not any(map(declares, owners(tests))):
            found.append(tests.relative_to(root).as_posix())
    return sorted(found)


def main(argv):
    root = pathlib.Path(argv[0] if argv else ".")
    found = undeclared(root)
    for path in found:
        print(f"check-test-modules: {path} is declared by no `mod tests;`, so its tests never run", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
