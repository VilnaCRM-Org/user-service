#!/usr/bin/env python3
"""Parser-based value invariants for the Config lockdown gate (#451).

Usage: config_invariants.py PROJECT_ROOT

Prints one "<file>: <message>" line per violated invariant and exits non-zero.
It fails closed: a missing parser, an unreadable file or a duplicate key is an
error, never a pass.
"""

import sys
from pathlib import Path

from config_invariants_compose import check_compose
from config_invariants_dockerfile import check_dockerfile
from config_invariants_phpinsights import check_phpinsights
from config_invariants_quality import (
    check_cors_config,
    check_dotenv,
    check_infection,
)


def main(argv):
    """Runs every check and prints the violations."""
    if len(argv) != 2:
        print("usage: config_invariants.py PROJECT_ROOT")
        return 2
    root = Path(argv[1])
    errors = []
    check_infection(root, errors)
    check_phpinsights(root, errors)
    check_cors_config(root, errors)
    check_dotenv(root, errors)
    check_compose(root, "docker-compose.yml", errors)
    check_compose(root, "docker-compose.prod.yml", errors)
    check_dockerfile(root, errors)
    for error in errors:
        print(error)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
