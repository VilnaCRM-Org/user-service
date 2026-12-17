#!/usr/bin/env python3
"""Fail when a migration is not expand-only.

A deployment runs the new migrations while the previous version still serves, so an `up` migration may
only add. It must not drop, rename or narrow, and it must not add a NOT NULL column without a default.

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


def check(path):
    text = COMMENT.sub(blank, path.read_text(encoding="utf-8"))
    for line, statement in statements(text):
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
