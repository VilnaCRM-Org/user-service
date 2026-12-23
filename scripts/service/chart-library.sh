#!/usr/bin/env bash
# Download the library chart of the platform (`vilna-service`) into the charts/ directory of the service chart.
#
# Usage: scripts/service/chart-library.sh [chart-dir]        (default deploy/helm/user-service)
#
# Helm renders a chart with a dependency only when charts/ holds it, and git ignores that directory: the publish workflow
# of the platform refuses a chart whose charts/ is in git. `make helm-test`, `make observability-lint` and the Tiltfile
# call this script first (make/platform.mk).
#
# The name, version and repository come from Chart.yaml and the digest of the OCI manifest from vilna-service.digest. The
# manifest must have that digest and the archive the digest that the manifest names, so a moved tag or a changed archive
# is refused. The publish workflow verifies the signature of the same digest again. Needs curl, python3 and network access
# to ghcr.io and its blob host; an archive that is already there and still matches is kept, without a request.
# Exit status: 0 the archive is in place; 1 the download or a digest check failed; 2 usage error or a wrong chart.
set -euo pipefail

if [[ $# -gt 1 || "${1:-}" == -* ]]; then
  echo "usage: scripts/service/chart-library.sh [chart-dir]" >&2
  exit 2
fi
chart="${1:-deploy/helm/user-service}"
chart="${chart%/}"
name="vilna-service"
digest_file="${chart}/${name}.digest"
if [[ ! -f "${chart}/Chart.yaml" || ! -f "${digest_file}" ]]; then
  echo "chart-library: ${chart} needs Chart.yaml and ${name}.digest" >&2
  exit 2
fi
pinned="$(tr -d '[:space:]' < "${digest_file}")"
if [[ ! "${pinned}" =~ ^sha256:[0-9a-f]{64}$ ]]; then
  echo "chart-library: ${digest_file} must hold one sha256 digest" >&2
  exit 2
fi
field() {
  sed -n "/^dependencies:/,/^[a-z]/s/^ *\\(- \\)\\{0,1\\}$1: *//p" "${chart}/Chart.yaml"
}
version="$(field version)"
repository="$(field repository)"
if [[ "$(field name)" != "${name}" || ! "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ || ! "${repository}" =~ ^oci://ghcr\.io/([a-z0-9/-]+)$ ]]; then
  echo "chart-library: Chart.yaml must have the one dependency ${name}, with an exact version, from oci://ghcr.io/" >&2
  exit 2
fi
path="${BASH_REMATCH[1]}/${name}"
target="${chart}/charts/${name}-${version}.tgz"
# The name starts with a dot, so Helm does not read the manifest as a chart.
manifest="${chart}/charts/.${name}.manifest.json"

digest_of() {
  sha256sum -- "$1" | sed 's/^\([0-9a-f]\{64\}\) .*/sha256:\1/'
}
layer_of() {
  python3 -I -c '
import json, sys
layers = json.load(open(sys.argv[1]))["layers"]
chart = [entry["digest"] for entry in layers if entry["mediaType"] == "application/vnd.cncf.helm.chart.content.v1.tar+gzip"]
if len(chart) != 1:
    sys.exit("chart-library: the manifest names no single chart archive")
print(chart[0])' "$1"
}
matches() {
  [[ -f "$1" && -f "$2" && "$(digest_of "$1")" == "${pinned}" && "$(digest_of "$2")" == "$(layer_of "$1")" ]]
}

if matches "${manifest}" "${target}"; then
  # The archive is a Make target that depends on the pinned digest and on Chart.yaml.
  touch -- "${target}"
  echo "chart-library: ${target} matches ${pinned}"
  exit 0
fi

work_dir="$(mktemp -d)"
trap 'rm -rf "${work_dir}"' EXIT
fetch=(curl --fail --silent --show-error --location --proto '=https' --retry 3 --max-time 60)
# The registry wants a token for a public package too; this anonymous one is no credential.
token="$("${fetch[@]}" "https://ghcr.io/token?scope=repository:${path}:pull" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["token"])')"
"${fetch[@]}" --header "Authorization: Bearer ${token}" --header 'Accept: application/vnd.oci.image.manifest.v1+json' \
  --output "${work_dir}/manifest" "https://ghcr.io/v2/${path}/manifests/${pinned}"
if [[ "$(digest_of "${work_dir}/manifest")" != "${pinned}" ]]; then
  echo "chart-library: the manifest of ${path} does not have the pinned digest ${pinned}" >&2
  exit 1
fi
layer="$(layer_of "${work_dir}/manifest")"
"${fetch[@]}" --header "Authorization: Bearer ${token}" --output "${work_dir}/chart.tgz" "https://ghcr.io/v2/${path}/blobs/${layer}"
if ! matches "${work_dir}/manifest" "${work_dir}/chart.tgz"; then
  echo "chart-library: the archive of ${path} does not have the digest ${layer} of its manifest" >&2
  exit 1
fi
rm -rf -- "${chart}/charts"
mkdir -p "${chart}/charts"
mv -- "${work_dir}/chart.tgz" "${target}"
mv -- "${work_dir}/manifest" "${manifest}"
echo "chart-library: downloaded ${name} ${version} (${pinned})"
