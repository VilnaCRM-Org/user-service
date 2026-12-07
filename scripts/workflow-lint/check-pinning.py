#!/usr/bin/env python3
"""Supply-chain pinning gate (#452), run by scripts/lint-workflows.sh.

Fails (exit 1, one `::error file=...,line=...::` annotation per finding) when:

- a `uses:` in .github/workflows or .github/actions is not a local `./` path, a
  `docker://...@sha256:<64 hex>` reference or `owner/repo[/path]@<40 hex SHA>` followed by a
  `# vX.Y.Z` version comment;
- an `image:` of a docker-compose file, a Dockerfile `FROM` (a reference to an earlier build
  stage is fine) or a `*_IMAGE` default of the Makefile or scripts/*.sh is not `name:tag@sha256:<64 hex>`;
- a `:latest` image reference appears in the Makefile, scripts/*.sh or a workflow;
- a `git clone` in a workflow has no `--branch`/`-b` (a clone of a default branch is floating).

There is no ignore mechanism: fix the cause.

Usage: check-pinning.py [repository-root]   (default: the repository containing this script)
"""

import os
import sys

from pinning_images import check_compose, check_dockerfiles, check_script_images
from pinning_scan import check_git_clone, check_uses


def main(argv):
    default = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    root = os.path.abspath(argv[1] if len(argv) > 1 else default)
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
