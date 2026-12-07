#!/usr/bin/env bash
# Lints .github/workflows with actionlint and zizmor, both pinned (#450).
#
# Used by `make lint-workflows` and by .github/workflows/workflow-lint.yml, so CI and a local run
# use the same versions and the same options. Any finding fails the run. There are no ignore
# comments and no ignore configuration: fix the cause.
#
# - actionlint: the release tarball for this platform, verified against the pinned SHA-256.
# - zizmor: the PyPI wheels pinned by hash in scripts/workflow-lint/zizmor-requirements.txt,
#   installed with `pip --require-hashes` into a throw-away virtual environment.
# - zizmor runs its online audits in GitHub Actions when GH_TOKEN is set (the workflow passes the
#   read-only workflow token) and offline everywhere else.
#
# - check-pinning.py (#452) runs with the Python of that same virtual environment, which also holds PyYAML
#   (pinned by hash in scripts/workflow-lint/pinning-requirements.txt), so it never depends on the system Python.
#   It checks: every `uses:` is a full-length commit SHA with a version comment, every
#   image is pinned by digest, and every `git clone` names a literal version tag. The stricter-than-zizmor
#   rules always run on the repository root and fail the run like any other finding.
#
# Usage: lint-workflows.sh [workflow-directory]   (default: .github/workflows)

set -euo pipefail

ACTIONLINT_VERSION="1.7.7"
ZIZMOR_VERSION="1.33.1"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-.github/workflows}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    platform="linux_amd64"
    actionlint_sha256="023070a287cd8cccd71515fedc843f1985bf96c436b7effaecce67290e7e0757"
    ;;
  Linux-aarch64 | Linux-arm64)
    platform="linux_arm64"
    actionlint_sha256="401942f9c24ed71e4fe71b76c7d638f66d8633575c4016efd2977ce7c28317d0"
    ;;
  Darwin-x86_64)
    platform="darwin_amd64"
    actionlint_sha256="28e5de5a05fc558474f638323d736d822fff183d2d492f0aecb2b73cc44584f5"
    ;;
  Darwin-arm64)
    platform="darwin_arm64"
    actionlint_sha256="2693315b9093aeacb4ebd91a993fea54fc215057bf0da2659056b4bc033873db"
    ;;
  *)
    echo "::error::Unsupported platform $(uname -s)-$(uname -m) for lint-workflows" >&2
    exit 1
    ;;
esac

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

archive="actionlint_${ACTIONLINT_VERSION}_${platform}.tar.gz"
curl --fail --silent --show-error --location --retry 3 \
  --output "$work/$archive" \
  "https://github.com/rhysd/actionlint/releases/download/v${ACTIONLINT_VERSION}/${archive}"
if [ "$(sha256_of "$work/$archive")" != "$actionlint_sha256" ]; then
  echo "::error::The actionlint archive does not match the pinned SHA-256" >&2
  exit 1
fi
mkdir "$work/actionlint"
tar -xzf "$work/$archive" -C "$work/actionlint" actionlint

# zizmor 1.33.1 wheels require Python 3.11 or newer; fail early with a clear message.
if ! python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)'; then
  echo "::error::zizmor ${ZIZMOR_VERSION} needs Python 3.11 or newer; found $(python3 --version 2>&1)" >&2
  exit 1
fi
python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --quiet --disable-pip-version-check --only-binary=:all: \
  --require-hashes --requirement "$root/scripts/workflow-lint/zizmor-requirements.txt" \
  --requirement "$root/scripts/workflow-lint/pinning-requirements.txt"

cd "$root"

echo "== actionlint ${ACTIONLINT_VERSION}"
shopt -s nullglob
workflow_files=("$target"/*.yml "$target"/*.yaml)
shopt -u nullglob
if [ "${#workflow_files[@]}" -eq 0 ]; then
  echo "::error::No workflow files found in $target" >&2
  exit 1
fi
status=0
"$work/actionlint/actionlint" -color "${workflow_files[@]}" || status=1

echo "== zizmor ${ZIZMOR_VERSION}"
# --no-ignores and --no-config: an ignore comment or a zizmor config file can never silence a finding.
zizmor_args=(--min-severity medium --no-progress --no-ignores --no-config)
if [ "${GITHUB_ACTIONS:-}" != "true" ] || [ -z "${GH_TOKEN:-}" ]; then
  echo "Running zizmor offline (online audits run in GitHub Actions with GH_TOKEN)"
  zizmor_args+=(--offline)
fi
"$work/venv/bin/zizmor" "${zizmor_args[@]}" "${workflow_files[@]}" || status=1

echo "== check-pinning (#452)"
"$work/venv/bin/python" "$root/scripts/workflow-lint/check-pinning.py" "$root" || status=1

exit "$status"
