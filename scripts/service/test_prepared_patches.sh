#!/usr/bin/env bash
# Self-test of prepared-patches.sh in a scratch repository. Run by `make platform-activation`.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/prepared-patches.sh"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
git -C "$scratch" init --quiet
mkdir "$scratch/patches"
echo old >"$scratch/file"

# expect <status> <case>
expect() {
  local status=0
  (cd "$scratch" && "$script" patches) >/dev/null 2>&1 || status=$?
  [ "$status" = "$1" ] || { echo "test_prepared_patches: $2 ended with $status, not $1" >&2; exit 1; }
}
patch_of() { printf -- '--- a/file\n+++ b/file\n@@ -1 +1 @@\n-%s\n+new\n' "$1"; }

expect 0 'a folder without patches'
patch_of old >"$scratch/patches/b.patch"
expect 0 'a patch that applies'
patch_of other >"$scratch/patches/a.patch"
expect 1 'a stale patch before a good one'
echo 'test_prepared_patches: ok'
