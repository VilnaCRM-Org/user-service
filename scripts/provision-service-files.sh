#!/bin/sh
# Give an existing service the deploy files that it owns, which the template sync never brings.
#
# Usage: scripts/provision-service-files.sh TEMPLATE_CHECKOUT [SERVICE_DIR]
#
# Copies each service-owned path from TEMPLATE_CHECKOUT when SERVICE_DIR (default .) does not have it.
# An existing file is never touched, so a second run changes nothing. The release.yaml of the template
# is not copied; a missing one is written as the placeholder of this service, which the shape check of
# service-ci.yml accepts as a new file. The service name is the repository name, taken from
# SERVICE_REPOSITORY, GITHUB_REPOSITORY or the remote origin of SERVICE_DIR. POSIX shell, so that it
# runs on macOS and Linux.
# Exit status: 0 done; 1 a copy failed; 2 usage error.
set -eu

if [ $# -lt 1 ] || [ $# -gt 2 ] || [ -z "$1" ]; then
  echo "usage: scripts/provision-service-files.sh TEMPLATE_CHECKOUT [SERVICE_DIR]" >&2
  exit 2
fi
source_dir=$1
target_dir=${2:-.}
if [ ! -d "$source_dir/deploy/chart" ]; then
  echo "provision-service-files: $source_dir holds no deploy/chart" >&2
  exit 2
fi
if [ ! -d "$target_dir" ]; then
  echo "provision-service-files: $target_dir is not a directory" >&2
  exit 2
fi
target_dir=$(cd "$target_dir" && pwd)

# Ask for the name before anything is copied.
release="$target_dir/deploy/chart/release.yaml"
name=
if [ ! -e "$release" ]; then
  url=${SERVICE_REPOSITORY:-${GITHUB_REPOSITORY:-}}
  [ -n "$url" ] || url=$(git -C "$target_dir" remote get-url origin 2>/dev/null || true)
  url=${url%/}
  url=${url%.git}
  url=${url##*/}
  name=$(printf '%s' "${url##*:}" | tr '[:upper:]' '[:lower:]')
  if ! printf '%s\n' "$name" | grep -qE '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'; then
    echo "provision-service-files: no service name for release.yaml: set SERVICE_REPOSITORY" >&2
    exit 2
  fi
fi
cd "$source_dir"

# Keep in step with .templatesyncignore.
for path in deploy/chart/Chart.yaml deploy/chart/Chart.lock deploy/chart/vilna-service.digest \
  deploy/chart/values.yaml deploy/chart/values-*.yaml deploy/chart/tests deploy/chart/files deploy/routes deploy/flags \
  deploy/kafka deploy/verify/smoke; do
  [ -e "$path" ] || continue
  find "$path" -type f | LC_ALL=C sort | while IFS= read -r file; do
    [ -e "$target_dir/$file" ] && continue
    mkdir -p "$target_dir/$(dirname "$file")"
    cp "$file" "$target_dir/$file"
    echo "provision-service-files: created $file"
  done
done

# The exact bytes that the shape check compares.
if [ -n "$name" ]; then
  mkdir -p "$target_dir/deploy/chart"
  printf '# Written only by release-pr.yml of bootstrap-infrastructure. Do not edit.\nschemaVersion: 1\nservice: %s\n' \
    "$name" >"$release"
  echo "provision-service-files: created deploy/chart/release.yaml"
fi
