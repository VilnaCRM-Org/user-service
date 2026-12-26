#!/usr/bin/env bash
# Fail when a prepared patch no longer applies to the repository. Run by `make platform-activation`.
#
# Usage: prepared-patches.sh [folder]   (default: deploy/platform-activation), from the root of the repository
set -euo pipefail

status=0
for patch in "${1:-deploy/platform-activation}"/*.patch; do
  [ -e "$patch" ] || continue
  if ! git apply --check "$patch"; then
    echo "prepared-patches: $patch does not apply; renew it, or delete it when it was applied" >&2
    status=1
  fi
done
exit "$status"
