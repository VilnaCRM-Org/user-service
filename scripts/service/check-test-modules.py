#!/usr/bin/env python3
"""Fail on a `src/**/tests.rs` that no module declares: cargo never compiles it, so its tests never run.

Usage: check-test-modules.py [<root>]
The declaration is a `mod tests;` line in the file that owns the directory: `<directory>.rs`, `<directory>/mod.rs`,
or `lib.rs` or `main.rs` for a `tests.rs` beside them. A module with `#[path = "..."]` declares the file that it names,
relative to the declaring file's directory, and not the default one.
Exit status: 0 every file is declared; 1 one is not.
"""

import os
import pathlib
import re
import sys

# A comment, or a literal that may hold what looks like the start of one. Only a string of one line is kept, for the
# `#[path]` of a declaration; a raw string and one of several lines could hold what looks like a declaration.
COMMENT_OR_STRING = re.compile(r"""\bb?r(\#*)".*?"\1|('"')|("(?:\\.|[^"\\\n])*")|"(?:\\.|[^"\\])*"|//[^\n]*|/\*.*?\*/""", re.DOTALL)
# A module declared in its own file, with the `#[path]` that redirects it, if any.
DECLARATION = re.compile(
    r'^[ \t]*(?:#\[path\s*=\s*"(?P<path>[^"]+)"\]\s*)?(?:#\[[^\]\n]*\]\s*)*?'
    r'(?:#\[path\s*=\s*"(?P<later>[^"]+)"\]\s*(?:#\[[^\]\n]*\]\s*)*)?'
    r"(?:pub(?:\([a-z: ]+\))?\s+)?mod\s+(?P<name>\w+)\s*;",
    re.MULTILINE,
)
SKIPPED = frozenset({"target", ".git", "node_modules"})


def declarations(path):
    """The `(name, path attribute or None)` of every module that `path` declares in a file of its own."""
    text = COMMENT_OR_STRING.sub(lambda match: match.group(2) or match.group(3) or "", path.read_text(encoding="utf-8"))
    return [(found["name"], found["path"] or found["later"]) for found in DECLARATION.finditer(text)]


def owners(tests):
    directory = tests.parent
    return (
        directory.with_name(f"{directory.name}.rs"),
        directory / "mod.rs",
        directory / "lib.rs",
        directory / "main.rs",
    )


def declares(path):
    return path.is_file() and ("tests", None) in declarations(path)


def undeclared(root):
    """The paths, relative to `root`, of the test files of a source tree that nothing declares."""
    sources, redirected = [], set()
    for directory, directories, files in os.walk(root):
        directories[:] = [name for name in directories if name not in SKIPPED]
        sources += [pathlib.Path(directory) / name for name in files if name.endswith(".rs")]
    for source in sources:
        redirected.update(os.path.normpath(source.parent / target) for _, target in declarations(source) if target)
    found = [
        tests.relative_to(root).as_posix()
        for tests in sources
        if tests.name == "tests.rs"
        and "src" in tests.relative_to(root).parts
        and os.path.normpath(tests) not in redirected
        and not any(map(declares, owners(tests)))
    ]
    return sorted(found)


def main(argv):
    root = pathlib.Path(argv[0] if argv else ".")
    found = undeclared(root)
    for path in found:
        print(f"check-test-modules: {path} is declared by no `mod tests;`, so its tests never run", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
