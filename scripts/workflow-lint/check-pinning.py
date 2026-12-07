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
import re
import sys

SKIP_DIRS = {".git", "node_modules", "vendor", "var"}
SHA_USES = re.compile(r"^[\w.-]+/[\w.-]+(/[\w./-]+)?@[0-9a-f]{40}$")
DIGEST = re.compile(r"@sha256:[0-9a-f]{64}$")
VERSION_COMMENT = re.compile(r"^(v?\d[\w.+-]*|release-[\w.-]+)(\s|$)")
USES_LINE = re.compile(
    r"^\s*(?:-\s+)?uses:\s*(?P<ref>[^\s#]+)\s*(?:#\s*(?P<comment>.*))?$"
)
VAR_DEFAULT = re.compile(r"\$\{[A-Za-z_]\w*(?::?-(?P<default>[^${}]*))?\}")
FROM_LINE = re.compile(
    r"^\s*FROM\s+(?:--\S+\s+)*(?P<ref>\S+)(?:\s+AS\s+(?P<stage>\S+))?", re.IGNORECASE
)
IMAGE_LINE = re.compile(r"^\s*image:\s*(?P<ref>.+?)\s*(?:#.*)?$")
IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
IMAGE_VAR_SH = re.compile(r"\b\w*_IMAGE\w*:-(?P<ref>[^}]+)\}")
LATEST = re.compile(r"[\w./-]+:latest\b")


def finding(root, path, number, message):
    print(f"::error file={os.path.relpath(path, root)},line={number}::{message}")
    return 1


def read_lines(path):
    with open(path, encoding="utf-8") as handle:
        return handle.read().splitlines()


def walk(root, matcher):
    for current, dirs, files in os.walk(root):
        dirs[:] = [name for name in dirs if name not in SKIP_DIRS]
        for name in files:
            if matcher(name):
                yield os.path.join(current, name)


def resolve(value):
    """Replaces every ${VAR:-default} by its default so the image that a fresh checkout runs is checked."""
    previous = None
    value = value.strip().strip("'\"")
    while previous != value:
        previous = value
        value = VAR_DEFAULT.sub(lambda match: match.group("default") or "", value)
    return value


def image_problem(ref):
    ref = resolve(ref)
    if not DIGEST.search(ref):
        return f"image '{ref}' is not pinned by digest; use name:tag@sha256:<64 hex>"
    name = ref.rsplit("@", 1)[0]
    tag = name.rsplit("/", 1)[-1].partition(":")[2]
    if not tag or tag == "latest":
        return f"image '{ref}' needs an explicit version tag next to its digest, not ':latest'"
    return None


def uses_problem(ref, comment):
    if ref.startswith("./"):
        return None
    if ref.startswith("docker://"):
        return (
            None
            if DIGEST.search(ref)
            else f"'{ref}' must be pinned with @sha256:<64 hex>"
        )
    if not SHA_USES.match(ref):
        return (
            f"'{ref}' must be pinned to a full-length commit SHA (owner/repo@<40 hex>)"
        )
    if not comment or not VERSION_COMMENT.match(comment.strip()):
        return f"'{ref}' needs a version comment such as '# v1.2.3' after the SHA"
    return None


def check_uses(root):
    errors = 0
    paths = os.path.join(root, ".github")
    for path in walk(paths, lambda n: n.endswith((".yml", ".yaml"))):
        relative = os.path.relpath(path, paths)
        if not relative.startswith(("workflows", "actions")):
            continue
        for number, line in enumerate(read_lines(path), 1):
            match = USES_LINE.match(line)
            problem = match and uses_problem(
                match.group("ref").strip("'\""), match.group("comment")
            )
            errors += finding(root, path, number, problem) if problem else 0
    return errors


def check_git_clone(root):
    errors = 0
    for path in walk(
        os.path.join(root, ".github", "workflows"),
        lambda n: n.endswith((".yml", ".yaml")),
    ):
        text = "\n".join(read_lines(path)).replace("\\\n", " ")
        for number, line in enumerate(text.splitlines(), 1):
            if re.search(r"\bgit\s+clone\b", line) and not re.search(
                r"\s(--branch|-b)[\s=]", line
            ):
                errors += finding(
                    root,
                    path,
                    number,
                    "git clone without --branch clones a floating default branch",
                )
    return errors


def check_compose(root):
    errors = 0
    for path in walk(root, lambda n: re.match(r"(docker-)?compose.*\.ya?ml$", n)):
        for number, line in enumerate(read_lines(path), 1):
            match = IMAGE_LINE.match(line)
            problem = match and image_problem(match.group("ref"))
            errors += finding(root, path, number, problem) if problem else 0
    return errors


def check_dockerfiles(root):
    errors = 0
    for path in walk(
        root,
        lambda n: n == "Dockerfile"
        or n.startswith("Dockerfile.")
        or n.endswith(".Dockerfile"),
    ):
        stages = set()
        for number, line in enumerate(read_lines(path), 1):
            match = FROM_LINE.match(line)
            if not match:
                continue
            ref = match.group("ref")
            problem = (
                None
                if ref.lower() in stages or ref == "scratch"
                else image_problem(ref)
            )
            errors += finding(root, path, number, problem) if problem else 0
            stages.add((match.group("stage") or "").lower())
    return errors


def check_script_images(root):
    errors = 0
    scripts = os.path.join(root, "scripts")
    paths = [os.path.join(root, "Makefile")] + list(
        walk(scripts, lambda n: n.endswith(".sh"))
    )
    paths += list(
        walk(
            os.path.join(root, ".github", "workflows"),
            lambda n: n.endswith((".yml", ".yaml")),
        )
    )
    for path in filter(os.path.isfile, paths):
        for number, line in enumerate(read_lines(path), 1):
            errors += check_script_line(root, path, number, line)
    return errors


def check_script_line(root, path, number, line):
    if line.lstrip().startswith("#"):
        return 0
    match = (IMAGE_VAR_SH if path.endswith(".sh") else IMAGE_VAR).search(line)
    problem = match and image_problem(match.group("ref"))
    if not problem and LATEST.search(line):
        problem = f"floating image reference '{LATEST.search(line).group(0)}'"
    return finding(root, path, number, problem) if problem else 0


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
