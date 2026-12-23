#!/usr/bin/env python3
"""Fail when SQL in the production sources or in a migration needs session state.

The service runs behind PgBouncer in transaction mode, where two statements of one session may run on
different server connections. Session state therefore must not be used: SET, RESET, advisory locks,
LISTEN, NOTIFY, PREPARE, DEALLOCATE, DECLARE ... CURSOR, temporary tables and a search_path change.

One exception, listed in DIRECT_SESSION: the migrate command takes its lock and lifts its lock wait with a SET on the
connection that it has checked to be direct, never through the pooler.

Usage: pooler-safety.py [path ...]   (default: crates/ and migrations/ under the current directory)
Exit status: 0 clean, 1 violations (one line `file:line: reason` each), 2 usage error.

What is read: every `*.sql` file as a list of statements, and every Rust string literal of a `*.rs` file
that is not a test file (`tests.rs`, a `tests/` directory) as one statement. Comments are ignored.
"""
import pathlib
import re
import sys

# A keyword counts when it is written in one letter case (`SET` or `set`), so that prose such as "Set-Cookie" or
# "Listen to" in a message is not read as a statement.
SESSION_STATEMENTS = [
    (re.compile(r"^(?:SET|set)\s+(?:(?:SESSION|LOCAL|session|local)\s+)?(?:(?:TIME\s+ZONE|ROLE|CONSTRAINTS|SESSION\s+AUTHORIZATION|time\s+zone|role|constraints)\b|[\w.]+\s*(?:=|TO\b|to\b))"), "SET changes session state"),
    (re.compile(r"^(?:RESET|reset)\s+[\w.]+\s*$"), "RESET changes session state"),
    (re.compile(r"^(?:LISTEN|listen)\s+[\w\"*]+\s*$"), "LISTEN holds a session"),
    (re.compile(r"^(?:UNLISTEN|unlisten)\s+[\w\"*]+\s*$"), "UNLISTEN belongs to a LISTEN session"),
    (re.compile(r"^(?:NOTIFY|notify)\s+[\w\"]+\s*(?:,|$)"), "NOTIFY needs a LISTEN session"),
    (re.compile(r"^(?:PREPARE|prepare)\s+\w+\s*(?:\(|\bAS\b|\bas\b)"), "PREPARE creates a named prepared statement"),
    (re.compile(r"^(?:DEALLOCATE|deallocate)\s+(?:(?:PREPARE|prepare)\s+)?[\w]+\s*$"), "DEALLOCATE drops a named prepared statement"),
    (re.compile(r"^(?:DECLARE|declare)\s+\S+\s+(?:\w+\s+)*(?:CURSOR|cursor)\b"), "DECLARE CURSOR holds a session cursor"),
]
ANYWHERE = [
    (re.compile(r"\bpg_(?:try_)?advisory_(?:xact_)?lock(?:_shared)?\b", re.I), "an advisory lock is session state"),
    (re.compile(r"\bpg_advisory_unlock(?:_all|_shared)?\b", re.I), "an advisory lock is session state"),
    (re.compile(r"\bCREATE\s+(?:GLOBAL\s+|LOCAL\s+)?TEMP(?:ORARY)?\s+TABLE\b", re.I), "a temporary table is session state"),
    (re.compile(r"\bsearch_path\b", re.I), "search_path is session state"),
    (re.compile(r"\bset_config\s*\(", re.I), "set_config changes session state"),
]
# The statements, file by file, that run only on a connection that is checked to be direct.
DIRECT_SESSION = {
    "crates/service/src/command/migrate/lock.rs": frozenset(
        {"SET lock_timeout = 500", "SET lock_timeout = 0", "RESET lock_timeout"}
    ),
}
LITERAL = re.compile(r'r(#*)"(.*?)"\1|"((?:[^"\\]|\\.)*)"', re.S)
SQL_COMMENT = re.compile(r"--[^\n]*|/\*.*?\*/", re.S)
RUST_COMMENT = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)


def blank(match):
    """Replaces a comment by the same number of newlines so that line numbers stay right."""
    return "\n" * match.group(0).count("\n")


def violations_of(statement, line):
    text = statement.strip()
    for pattern, reason in SESSION_STATEMENTS:
        if pattern.search(text):
            yield line, reason
    for pattern, reason in ANYWHERE:
        if pattern.search(text):
            yield line, reason


def sql_statements(text):
    """Yields (line, statement) of a SQL text split on semicolons."""
    line = 1
    for part in text.split(";"):
        stripped = part.lstrip()
        start = line + part[: len(part) - len(stripped)].count("\n")
        if stripped:
            yield start, stripped
        line += part.count("\n")


def scan_sql(path):
    text = SQL_COMMENT.sub(blank, path.read_text(encoding="utf-8"))
    for line, statement in sql_statements(text):
        yield from violations_of(statement, line)


def scan_rust(path, allowed=frozenset()):
    source = RUST_COMMENT.sub(blank, path.read_text(encoding="utf-8"))
    for match in LITERAL.finditer(source):
        literal = match.group(2) if match.group(2) is not None else match.group(3)
        # A literal that starts with a blank continues a statement that concat! joins (`" SET revoked = TRUE"` after
        # `"UPDATE "`); a statement of its own starts with its keyword.
        if literal[:1].isspace() or literal in allowed:
            continue
        line = source.count("\n", 0, match.start()) + 1
        for offset, statement in sql_statements(literal):
            yield from violations_of(statement, line + offset - 1)


def is_test_source(path):
    return path.name == "tests.rs" or "tests" in path.parts or "benches" in path.parts


def files(roots):
    for root in roots:
        if root.is_file():
            yield root
            continue
        for path in sorted(root.rglob("*")):
            if "target" in path.parts or not path.is_file():
                continue
            if path.suffix == ".sql" or (path.suffix == ".rs" and not is_test_source(path)):
                yield path


def main(argv):
    roots = [pathlib.Path(a) for a in argv] or [pathlib.Path("crates"), pathlib.Path("migrations")]
    missing = [str(r) for r in roots if not r.exists()]
    if missing and argv:
        print("pooler-safety: no such path: " + ", ".join(missing), file=sys.stderr)
        return 2
    found = 0
    for path in files([r for r in roots if r.exists()]):
        scan = scan_sql if path.suffix == ".sql" else scan_rust
        allowed = DIRECT_SESSION.get(path.as_posix(), frozenset())
        for line, reason in scan(path, allowed) if scan is scan_rust else scan(path):
            print(f"{path}:{line}: {reason} (not allowed behind a pooler in transaction mode)")
            found += 1
    if found:
        print(f"pooler-safety: {found} violation(s)", file=sys.stderr)
        return 1
    print("pooler-safety: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
