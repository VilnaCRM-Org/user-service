#!/usr/bin/env python3
"""Supply-chain pinning gate (#452), run by scripts/lint-workflows.sh.

Fails (exit 1, one `::error file=...,line=...::` annotation per finding) when:

- a `uses:` in .github/workflows or .github/actions is not a local `./` path, a
  `docker://...@sha256:<64 hex>` reference or `owner/repo[/path]@<40 hex SHA>` followed by a
  `# vX.Y.Z` version comment;
- a job `container` or service `image` of a workflow, an `image:` of a docker-compose file, a
  Dockerfile `FROM` (a reference to an earlier build stage is fine) or a `*_IMAGE` default of the
  Makefile or scripts/*.sh is not `name:tag@sha256:<64 hex>`; a `${X_IMAGE:-default}` in
  scripts/*.sh is an environment-overridable pin and fails too;
- a `:latest` image reference appears in the Makefile, scripts/*.sh or a workflow;
- the word `clone` appears in the run text of a workflow or action outside the canonical form
  `git clone [--depth N] --branch <version tag such as v1.2.3> https://<url> [<dir>]` (a default
  branch, a branch name, a variable, a quote, a substitution or a redirection fails closed).

YAML is parsed with PyYAML, so every spelling of a key is seen, and only the places where GitHub
Actions or Compose read a key are checked: `jobs.<id>.uses`, `steps[*].uses`, `runs.steps[*].uses`,
`runs.image` of a Docker action, `jobs.<id>.container`, `jobs.<id>.services.<n>.image` and the
`services.<n>.image` of a compose file. A mapping that repeats an explicit key is a finding too
(GitHub Actions and Compose reject it, and a later duplicate `image:` would escape the gate). The gate fails closed: it exits 1 when PyYAML is missing,
when the root is not a directory or has no .github/workflows/*.yml|*.yaml file, and when a YAML
file cannot be parsed. There is no ignore mechanism and no environment override: fix the cause.

Usage: check-pinning.py [repository-root]   (default: the repository containing this script)
"""

import os
import sys

try:
    import yaml  # noqa: F401  (a missing parser must fail the gate, never pass it)
except ImportError:
    print(
        "::error::check-pinning needs PyYAML: install python3-yaml, or pip install pyyaml "
        "into a virtualenv (PEP 668-safe); make lint-workflows provisions it"
    )
    sys.exit(1)

from pinning_clone import check_git_clone
from pinning_duplicates import check_duplicate_keys
from pinning_files import walk
from pinning_images import check_compose, check_dockerfiles
from pinning_scan import check_uses, check_workflow_images
from pinning_scripts import check_script_images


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
        check_duplicate_keys,
        check_uses,
        check_workflow_images,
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
