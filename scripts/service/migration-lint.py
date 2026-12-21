#!/usr/bin/env python3
"""Fail when a migration is not expand-only.

A deployment runs the new migrations while the previous version still serves, so an `up` migration may
only add. It must not drop, rename or narrow, and it must not add a NOT NULL column without a default. It must not
build an index on a table that an earlier migration created without CONCURRENTLY, because the plain build holds a lock
that blocks every write to the table for as long as it takes (an index on a table created by the same migration is
empty and fine; the concurrent build needs a no-transaction file, see `20271221000000_add_mail_deliveries_failed_idx`).

Usage: migration-lint.py [path ...]   (default: migrations/ under the current directory)
Only `*.up.sql` files are read (a `down` migration drops what the `up` one created).
Exit status: 0 clean, 1 violations (one line `file:line: reason` each), 2 usage error.
"""
import pathlib
import re
import sys

RULES = [
    (re.compile(r"\bDROP\s+(?:TABLE|COLUMN|INDEX|SCHEMA|TYPE|CONSTRAINT|VIEW|SEQUENCE|TRIGGER)\b", re.I), "drops an object"),
    (re.compile(r"\bRENAME\b", re.I), "renames an object"),
    (re.compile(r"\bTRUNCATE\b", re.I), "truncates a table"),
    (re.compile(r"\bALTER\s+COLUMN\s+\S+\s+(?:SET\s+DATA\s+)?TYPE\b", re.I), "changes or narrows a column type"),
    (re.compile(r"\bALTER\s+COLUMN\s+\S+\s+SET\s+NOT\s+NULL\b", re.I), "adds NOT NULL to an existing column"),
]
ADD_COLUMN = re.compile(r"\bADD\s+(?:COLUMN\s+)?(?:IF\s+NOT\s+EXISTS\s+)?(?!CONSTRAINT\b|PRIMARY\b|UNIQUE\b|FOREIGN\b|CHECK\b)(\S+)\s+([^,]*)", re.I)
CREATE_TABLE = re.compile(r"^CREATE\s+(?:(?:GLOBAL\s+|LOCAL\s+)?(?:TEMP|TEMPORARY|UNLOGGED)\s+)?TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?([\w.\"]+)", re.I)
CREATE_INDEX = re.compile(
    r"^CREATE\s+(?:UNIQUE\s+)?INDEX\s+(?P<concurrently>CONCURRENTLY\s+)?(?:IF\s+NOT\s+EXISTS\s+)?(?:(?!ON\b)[\w.\"]+\s+)?ON\s+(?:ONLY\s+)?(?P<table>[\w.\"]+)",
    re.I,
)
COMMENT = re.compile(r"--[^\n]*|/\*.*?\*/", re.S)


def blank(match):
    return "\n" * match.group(0).count("\n")


def statements(text):
    line = 1
    for part in text.split(";"):
        stripped = part.lstrip()
        start = line + part[: len(part) - len(stripped)].count("\n")
        if stripped:
            yield start, stripped
        line += part.count("\n")


def table_name(raw):
    """The bare, lower-case name of a table written as `name`, `"name"` or `schema.name`."""
    return raw.replace('"', "").rsplit(".", 1)[-1].lower()


def read(path):
    return COMMENT.sub(blank, path.read_text(encoding="utf-8"))


def tables_created(path):
    return {table_name(m.group(1)) for _, statement in statements(read(path)) if (m := CREATE_TABLE.match(statement))}


def tables_created_before(path):
    """The tables that the `up` migrations that sort before this one create."""
    tables = set()
    for earlier in sorted(path.parent.glob("*.up.sql")):
        if earlier.name < path.name:
            tables |= tables_created(earlier)
    return tables


def check(path):
    text = read(path)
    existing = None
    for line, statement in statements(text):
        index = CREATE_INDEX.match(statement)
        if index and not index.group("concurrently"):
            if existing is None:
                existing = tables_created_before(path)
            if table_name(index.group("table")) in existing:
                yield line, "builds an index on an existing table without CONCURRENTLY"
        for pattern, reason in RULES:
            if pattern.search(statement):
                yield line, reason
        if re.match(r"ALTER\s+TABLE\b", statement, re.I):
            for column in ADD_COLUMN.finditer(statement):
                definition = column.group(2)
                if re.search(r"\bNOT\s+NULL\b", definition, re.I) and not re.search(r"\bDEFAULT\b", definition, re.I):
                    yield line, "adds a NOT NULL column without a default"


def main(argv):
    roots = [pathlib.Path(a) for a in argv] or [pathlib.Path("migrations")]
    missing = [str(r) for r in roots if not r.exists()]
    if missing and argv:
        print("migration-lint: no such path: " + ", ".join(missing), file=sys.stderr)
        return 2
    found = 0
    for root in (r for r in roots if r.exists()):
        paths = [root] if root.is_file() else sorted(root.glob("*.up.sql"))
        for path in paths:
            for line, reason in check(path):
                print(f"{path}:{line}: {reason} (a migration may only expand the schema)")
                found += 1
    if found:
        print(f"migration-lint: {found} violation(s)", file=sys.stderr)
        return 1
    print("migration-lint: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
