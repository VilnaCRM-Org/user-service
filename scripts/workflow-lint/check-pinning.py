#!/usr/bin/env python3
"""Supply-chain pinning gate (#452), run by scripts/lint-workflows.sh.

Fails (exit 1, one `::error file=...,line=...::` annotation per finding) when:

- a `uses:` in .github/workflows or .github/actions is not a local `./` path, a
  `docker://...@sha256:<64 hex>` reference or `owner/repo[/path]@<40 hex SHA>` followed by a
  `# vX.Y.Z` version comment;
- an `image:` of a docker-compose file, a Dockerfile `FROM` (a reference to an earlier build
  stage is fine) or a `*_IMAGE` default of the Makefile or scripts/*.sh is not `name:tag@sha256:<64 hex>`;
- a `:latest` image reference appears in the Makefile, scripts/*.sh or a workflow;
- a `git clone` in a workflow or action has no `--branch`/`-b`, or its value is not a literal
  version tag such as v1.2.3 (a default branch, a branch name or a variable is floating).

YAML is parsed with PyYAML, so every spelling of a key is seen. The gate fails closed: it exits 1
when PyYAML is missing, when the root is not a directory or has no .github/workflows/*.yml|*.yaml
file, and when a YAML file cannot be parsed. There is no ignore mechanism and no environment
override: fix the cause.

Usage: check-pinning.py [repository-root]   (default: the repository containing this script)
"""

import os
import sys

try:
    import yaml  # noqa: F401  (a missing parser must fail the gate, never pass it)
except ImportError:
    print("::error::check-pinning needs PyYAML (python3 -m pip install pyyaml)")
    sys.exit(1)

from pinning_clone import check_git_clone
from pinning_files import walk
from pinning_images import check_compose, check_dockerfiles, check_script_images
from pinning_scan import check_uses


def has_workflows(root):
    workflows = os.path.join(root, ".github", "workflows")
    return any(True for _ in walk(workflows, lambda n: n.endswith((".yml", ".yaml"))))


def main(argv):
    default = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    root = os.path.abspath(argv[1] if len(argv) > 1 else default)
    if not os.path.isdir(root) or not has_workflows(root):
        print(f"::error::{root} has no .github/workflows/*.yml|*.yaml file to check")
        return 1
    checks = (
        check_uses,
        check_git_clone,
        check_compose,
        check_dockerfiles,
        check_script_images,
    )
    errors = sum(check(root) for check in checks)
    print(f"check-pinning: {errors} finding(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
