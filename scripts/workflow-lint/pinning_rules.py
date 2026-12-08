"""Pinning rules of the supply-chain gate (#452): what a pinned `uses:` and image look like."""

import re

SHA_USES = re.compile(r"^[\w.-]+/[\w.-]+(/[\w./-]+)?@[0-9a-f]{40}$")
DIGEST = re.compile(r"@sha256:[0-9a-f]{64}$")
VERSION_COMMENT = re.compile(r"^(v?\d[\w.+-]*|release-[\w.-]+)(\s|$)")
VAR_DEFAULT = re.compile(r"\$\{[A-Za-z_]\w*(?::?[-=](?P<default>[^${}]*))\}")


def resolve(value):
    """Replaces every ${VAR:-default} by its default so the image that a fresh checkout runs is checked;
    any other `$` stays in the result, which image_problem rejects."""
    previous = None
    value = value.strip().strip("'\"")
    while previous != value:
        previous = value
        value = VAR_DEFAULT.sub(lambda match: match.group("default") or "", value)
    return value


def image_problem(ref):
    ref = resolve(ref)
    if "$" in ref:
        return (
            f"image '{ref}' is not resolvable; use a literal name:tag@sha256:<64 hex> "
            "or ${VAR:-name:tag@sha256:<64 hex>}"
        )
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
