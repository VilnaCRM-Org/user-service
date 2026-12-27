#!/usr/bin/env bash
# Self-test of chart-schemas.sh with stand-ins for docker and curl, run by `make helm-test`; nothing reads the network.
#
# Usage: scripts/service/chart-schemas-selftest.sh
# Exit status: 0 every case holds; 1 a case failed.
set -euo pipefail

service="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(mktemp -d)"
trap 'rm -rf "${root}"' EXIT
schemas="${root}/scripts/service/chart-schemas"
export STUB="${root}/stub"
mkdir -p "${STUB}" "${root}/deploy/chart" "${root}/scripts/service"
touch "${root}/deploy/chart/Chart.yaml"
cp "${service}/chart-schemas.sh" "${service}/helm-test.sh" "${root}/scripts/service/"
cat > "${STUB}/docker" << 'STAND_IN'
#!/usr/bin/env bash
[[ -f "${STUB}/render" ]] && cat "${STUB}/render"
STAND_IN
# Answers with the file named like the last part of the URL, or with 404; STUB/refused gives 429 for every request.
cat > "${STUB}/curl" << 'STAND_IN'
#!/usr/bin/env bash
while [[ $# -gt 1 ]]; do [[ "$1" != --output ]] || output="$2"; shift; done
if [[ -f "${STUB}/refused" ]]; then printf 429
elif [[ -f "${STUB}/${1##*/}" ]]; then cp "${STUB}/${1##*/}" "${output}"; printf 200
else printf 404; fi
STAND_IN
chmod +x "${STUB}/docker" "${STUB}/curl"

status=0
fail() {
  echo "chart-schemas-selftest: $*" >&2
  status=1
}

refresh() {
  PATH="${STUB}:${PATH}" DOCKER=docker KUBERNETES_SCHEMA_VERSION="$1" "${root}/scripts/service/chart-schemas.sh" > "${root}/out" 2>&1
}

# Each case starts from the schemas of one kind of Kubernetes and one of the catalog, at version 1.0.0.
start() {
  rm -rf "${schemas}" "${STUB}/refused"
  echo '{"properties":{"description":{"type":"string","description":"text"}}}' > "${STUB}/service-v1.json"
  echo '{"type":"object","description":"text"}' > "${STUB}/probe_v1.json"
  printf -- '---\napiVersion: %s\nkind: %s\n' v1 Service monitoring.example.org/v1 Probe > "${STUB}/render"
  refresh 1.0.0 || fail "the first refresh failed: $(cat "${root}/out")"
  rm -rf "${root}/before"
  cp -R "${schemas}" "${root}/before"
}

unchanged() {
  diff -r "${root}/before" "${schemas}" > /dev/null || fail "$1: the schemas were changed"
}

refused() {
  local version="$1" message="$2" code=0
  refresh "${version}" || code=$?
  [[ "${code}" -eq 1 ]] || fail "${message}: exit status ${code} instead of 1"
  grep -qF -- "${message}" "${root}/out" || fail "${message}: not in the output: $(cat "${root}/out")"
  unchanged "${message}"
}

holds() {
  [[ "$(cat "${schemas}/$1")" == "$2" ]] || fail "$1 is not $2"
}

start
holds v1.0.0/service-v1.schema '{"properties":{"description":{"type":"string"}}}'
holds v1.0.0/probe-monitoring-v1.schema '{"type":"object"}'
(cd "${schemas}/v1.0.0" && sha256sum --check --strict --status SHA256SUMS) || fail "SHA256SUMS does not fit the schemas"
refresh 1.0.0 || fail "the second refresh failed"
unchanged "a second refresh"

echo '{}' > "${STUB}/service-v1.json"
refused 1.0.0 'the source of service-v1.schema has changed'

# Another version of Kubernetes renews its own kinds, not those of the catalog.
refresh 1.1.0 || fail "the refresh for another Kubernetes version failed"
holds v1.1.0/service-v1.schema '{}'
start
echo '{}' > "${STUB}/probe_v1.json"
refused 1.1.0 'the source of probe-monitoring-v1.schema has changed'

start
touch "${STUB}/refused"
refused 1.0.0 'could not be downloaded (429)'

start
rm "${STUB}/probe_v1.json"
refused 1.0.0 'neither source has a schema of monitoring.example.org/v1 probe'

start
printf -- '---\napiVersion: monitoring.example.net/v1\nkind: Probe\n' >> "${STUB}/render"
refused 1.0.0 'share the name probe-monitoring-v1.schema'

for document in 'v1 ../v1;x' 'v1 a/b' '../../x/v1 Probe' 'example.org/../v1 Probe' 'example.org/v1/v1 Probe'; do
  start
  printf -- '---\napiVersion: %s\nkind: %s\n' "${document% *}" "${document#* }" >> "${STUB}/render"
  refused 1.0.0 'an invalid apiVersion or kind'
done

start
rm "${STUB}/render"
refused 1.0.0 'deploy/chart does not render with values-local.yaml'

[[ "${status}" -ne 0 ]] || echo "chart-schemas-selftest: every case holds"
exit "${status}"
