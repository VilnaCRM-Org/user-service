#!/usr/bin/env bash
# Refresh the JSON schemas that `make helm-test` validates the rendered chart with: `make chart-schemas`.
#
# Usage: scripts/service/chart-schemas.sh [chart-dir]        (default deploy/chart)
#
# helm-test reads scripts/service/chart-schemas/<Kubernetes version>/ only, without network access, so a kind of the
# chart that has no file there fails it. This script renders the chart with its three values files, downloads the schema
# of every kind (a kind of Kubernetes from yannh/kubernetes-json-schema, the strict set of the version; any other from
# the CRD catalog of Datree) and replaces the directory. SHA256SUMS there holds the checksum of every schema; helm-test
# verifies it. A download that gives another schema than the recorded one stops this script, because the CRD catalog has
# no versions. To accept new content, read it, remove its line and run the script again. A kind without a line is new and
# gets one; with another Kubernetes version all kinds of Kubernetes are new, those of the catalog are not.
# The name is the one of kubeconform, `<kind>-<first part of the group>-<version>`; the ending .schema and the one-line
# form keep the generated files away from prettier. The description texts, which validate nothing, are left out.
# Run it after the chart renders a new kind or API version, and after a change of KUBERNETES_SCHEMA_VERSION below.
# The chart needs its library chart: run scripts/service/chart-library.sh first (the target does). Needs Docker, curl,
# python3 and network access. HELM_UNITTEST_IMAGE and DOCKER are those of helm-test.sh.
# Exit status: 0 the directory is up to date; 1 a render, a download or a comparison failed (nothing is replaced); 2 usage error.
set -euo pipefail

if [[ $# -gt 1 || "${1:-}" == -* ]]; then
  echo "usage: scripts/service/chart-schemas.sh [chart-dir]" >&2
  exit 2
fi
chart="${1:-deploy/chart}"
chart="${chart%/}"
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
[[ -f "${chart}/Chart.yaml" ]] || { echo "chart-schemas: ${chart} is not a chart directory (no Chart.yaml)" >&2; exit 2; }
# The image and the version of the schemas have one source, helm-test.sh.
default_of() {
  sed -n "s/^: \"\${$1:=\(.*\)}\"\$/\1/p" scripts/service/helm-test.sh
}
image="${HELM_UNITTEST_IMAGE:-$(default_of HELM_UNITTEST_IMAGE)}"
version="v${KUBERNETES_SCHEMA_VERSION:-$(default_of KUBERNETES_SCHEMA_VERSION)}"
kubernetes="https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/${version}-standalone-strict"
catalog='https://raw.githubusercontent.com/datreeio/CRDs-catalog/main'

target=scripts/service/chart-schemas
work_dir="$(mktemp -d)"
trap 'rm -rf "${work_dir}"' EXIT
mkdir "${work_dir}/${version}"
for environment in local test prod; do
  "${DOCKER:-docker}" run --rm --network none --user "$(id -u):$(id -g)" -e HOME=/tmp -v "${PWD}:/repo:ro" -w /repo --entrypoint helm "${image}" \
    template release "${chart}" --namespace default --values "${chart}/values-${environment}.yaml" >> "${work_dir}/rendered" ||
    { echo "chart-schemas: ${chart} does not render with values-${environment}.yaml" >&2; exit 1; }
done

# Download $1 to $2. A missing file (404) returns 1; any other failure ends the script.
fetch() {
  local code
  code="$(curl --silent --show-error --location --proto '=https' --retry 5 --retry-all-errors --max-time 60 --output "$2" --write-out '%{http_code}' "$1")" || code=failed
  case "${code}" in
  200) return 0 ;;
  404) return 1 ;;
  *) echo "chart-schemas: $1 could not be downloaded (${code})" >&2; exit 1 ;;
  esac
}

# A description is a text only where it is a keyword; a property of that name holds a schema and stays.
compact='
import json, sys
def strip(node):
    if isinstance(node, dict):
        return {k: strip(v) for k, v in node.items() if not (k == "description" and isinstance(v, str))}
    return [strip(v) for v in node] if isinstance(node, list) else node
print(json.dumps(strip(json.load(sys.stdin)), sort_keys=True, separators=(",", ":")))'

# The apiVersion and the kind of each document are its two unindented lines with these keys.
kinds="$(awk '/^---/ { api = "" } /^apiVersion: / { api = $2 } /^kind: / { print api, tolower($2) }' "${work_dir}/rendered" | tr -d "\"'" | sort -u)"
while read -r api kind; do
  # Both become part of a file name and of a URL, so nothing but the form of Kubernetes names passes.
  if [[ ! "${api}" =~ ^([a-z0-9]([a-z0-9.-]*[a-z0-9])?/)?v[0-9a-z]+$ || ! "${kind}" =~ ^[a-z0-9]+$ ]]; then
    printf 'chart-schemas: the chart renders a document with an invalid apiVersion or kind: %q %q\n' "${api}" "${kind}" >&2
    exit 1
  fi
  group=''
  [[ "${api}" != */* ]] || group="${api%/*}"
  name="${kind}-${group:+${group%%.*}-}${api##*/}.schema"
  file="${work_dir}/${version}/${name}"
  if [[ -e "${file}" ]]; then
    echo "chart-schemas: two API groups of the chart share the name ${name}, which kubeconform cannot tell apart" >&2
    exit 1
  fi
  known=("${target}/${version}/SHA256SUMS")
  if ! fetch "${kubernetes}/${name%.schema}.json" "${work_dir}/schema"; then
    known=("${target}"/*/SHA256SUMS)
    if ! fetch "${catalog}/${group}/${kind}_${api##*/}.json" "${work_dir}/schema"; then
      echo "chart-schemas: neither source has a schema of ${api} ${kind}" >&2
      exit 1
    fi
  fi
  python3 -c "${compact}" < "${work_dir}/schema" > "${file}"
  recorded="$(awk -v name="${name}" '$2 == name { print $1 }' "${known[@]}" 2> /dev/null || true)"
  if [[ -z "${recorded}" ]]; then
    echo "chart-schemas: ${name} is new"
  elif ! sha256sum --check --strict --status <<< "${recorded}  ${file}"; then
    echo "chart-schemas: the source of ${name} has changed; read it, remove its line from SHA256SUMS and run this again" >&2
    exit 1
  fi
done <<< "${kinds}"
(cd "${work_dir}/${version}" && sha256sum -- *.schema > SHA256SUMS)

rm -rf "${target}"
mkdir "${target}"
cp -R "${work_dir}/${version}" "${target}/"
echo "chart-schemas: ${target}/${version} holds the schemas of $(wc -l < "${target}/${version}/SHA256SUMS" | tr -d ' ') kinds"
