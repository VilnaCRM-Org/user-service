#!/usr/bin/env bash
# Check the Helm chart of the web service (story 15.2): `make helm-test`.
#
# Usage: scripts/service/helm-test.sh [chart-dir]        (default deploy/chart)
#
# Steps, all in containers so that no Helm or kubeconform is needed on the host:
#   1. `helm lint --strict` with each of values-local.yaml, values-test.yaml and values-prod.yaml;
#   2. a render without values fails (values.schema.json and the `required` checks), and a render without
#      frontendBaseUrl fails with the name of the key;
#   3. `helm unittest --strict` of the suites in <chart-dir>/tests/ (it fails on any StatefulSet, PVC or CNPG Cluster);
#   4. `helm template` with each values file, checked by kubeconform against the committed schemas in chart-schemas/ (no
#      network; a kind without a schema fails: run `make chart-schemas`), and a grep of the rendered kinds for StatefulSet, PersistentVolumeClaim and the CloudNativePG Cluster;
#   5. the hook Jobs (migrate, gate-client and the lanes of the gate) get new names from another digest, value, chart
#      version, script or template, the same names from the same input, and five different names when a long release name
#      is cut;
#   6. every variable of the "Service settings" and "Application settings" tables of docs/environment.md can be set:
#      a name outside the chart-managed and credential lists reaches the ConfigMap through `config`, and those two lists
#      name documented variables only;
#   7. the renders for test and production pass the offline admission checker of the platform (bootstrap-infrastructure,
#      pinned by commit and sha256) and the limits of the platform that it does not cover (platform-chart-check.py).
# The chart depends on the library chart of the platform: run scripts/service/chart-library.sh first (the target does).
# Environment, each with the default below (HELM_TEST_DOCKER_ARGS has none): HELM_UNITTEST_IMAGE (helm-unittest ships Helm itself, so one image lints,
# tests and renders the chart), KUBECONFORM_IMAGE, KUBERNETES_SCHEMA_VERSION, PLATFORM_ADMISSION_CHECKER (a local copy of the checker, which must have the pinned sha256) and DOCKER (default docker). Images carry a
# tag and a digest. The step needs network access for the images and the admission checker, not for the schemas.
# The templates of the chart end in .yaml.txt (Go-template text is no YAML for yamllint and prettier, whose
# configuration is protected). helm-unittest reads rendered text as structured YAML only for a template that ends in
# .yaml, so the unit tests run on a copy of the chart that drops the .txt (the sibling notification-service does the same).
# Exit status: 0 the chart is valid; 1 a check failed; 2 usage error or a tool that could not run.
set -euo pipefail

if [[ $# -gt 1 || ( $# -eq 1 && ( "$1" == "-h" || "$1" == "--help" ) ) ]]; then
  echo "usage: scripts/service/helm-test.sh [chart-dir]" >&2
  [[ $# -eq 1 && ( "$1" == "-h" || "$1" == "--help" ) ]] && exit 0
  exit 2
fi
chart="${1:-deploy/chart}"
chart="${chart%/}"

docker_cmd="${DOCKER:-docker}"
: "${HELM_UNITTEST_IMAGE:=helmunittest/helm-unittest:4.3.2-1.3.0@sha256:417b0cd795f7448a0489d4434997b032074a8c89268abc35f37a334621dd224e}"
: "${KUBECONFORM_IMAGE:=ghcr.io/yannh/kubeconform:v0.8.0@sha256:faffaf43f95aa6425306e1ab8d6fcad72acb9049158f38e574c085ea1ec0f64e}"
: "${KUBERNETES_SCHEMA_VERSION:=1.32.0}"
if ! command -v "${docker_cmd}" > /dev/null 2>&1; then
  echo "helm-test: ${docker_cmd} is not available" >&2
  exit 2
fi

# The checker of the commit that docs/platform.md compares the chart with; raise both values together.
ADMISSION_CHECKER_COMMIT=537ec850e54998a12e8a98cfef8a37f98b21268d
ADMISSION_CHECKER_SHA256=a5c1809abb8f5d698858bfe5a1430449a3c48d71695ffffe9b2bf9d8c5b9588a

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${root}"
if [[ ! -f "${chart}/Chart.yaml" ]]; then
  echo "helm-test: ${chart} is not a chart directory (no Chart.yaml)" >&2
  exit 2
fi
shopt -s nullglob
values_files=("${chart}"/values-local.yaml "${chart}"/values-test.yaml "${chart}"/values-prod.yaml)
for values in "${values_files[@]}"; do
  [[ -f "${values}" ]] || { echo "helm-test: ${values} is missing" >&2; exit 2; }
done

work_dir="$(mktemp -d)" || { echo "helm-test: could not create a temporary directory" >&2; exit 2; }
trap 'rm -rf "${work_dir}"' EXIT
cp -R "${chart}" "${work_dir}/chart"
for template in "${work_dir}"/chart/templates/*.yaml.txt; do
  mv -- "${template}" "${template%.txt}"
done
for file in "${work_dir}"/chart/templates/* "${work_dir}"/chart/tests/*.yaml; do
  [[ -f "${file}" ]] && sed -i.bak 's/\.yaml\.txt/.yaml/g' "${file}" && rm -f -- "${file}.bak"
done

# HELM_TEST_DOCKER_ARGS: extra `docker run` arguments of the tool containers, for a host behind a TLS-inspecting proxy
# (for example --network host -v /ca.pem:/ca.pem:ro -e SSL_CERT_FILE=/ca.pem -e HTTPS_PROXY=http://proxy:3128).
extra_args=()
if [[ -n "${HELM_TEST_DOCKER_ARGS:-}" ]]; then
  read -r -a extra_args <<< "${HELM_TEST_DOCKER_ARGS}"
fi
common=("${docker_cmd}" run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp "${extra_args[@]}" -v "${root}:/repo:ro" -v "${work_dir}:/work" -w /repo)
helm=("${common[@]}" --entrypoint helm "${HELM_UNITTEST_IMAGE}")
unittest=("${docker_cmd}" run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp -v "${work_dir}/chart:/chart" -w /chart "${HELM_UNITTEST_IMAGE}")
# No network and no other source: only the committed schemas of exactly this Kubernetes version count. kubeconform wants
# names that end in .json, which prettier would format in the repository, so the copy gets them. A file without a
# checksum fails.
schemas="scripts/service/chart-schemas/v${KUBERNETES_SCHEMA_VERSION}"
mkdir "${work_dir}/schemas"
if [[ -f "${schemas}/SHA256SUMS" ]]; then
  if ! (cd "${schemas}" && sha256sum --check --strict --quiet SHA256SUMS); then
    echo "helm-test: a schema in ${schemas} is not the one of SHA256SUMS; restore it or run make chart-schemas" >&2
    exit 1
  fi
  if ! diff <(awk '{ print "./" $2 }' "${schemas}/SHA256SUMS" | sort) <(cd "${schemas}" && find . -mindepth 1 ! -name SHA256SUMS | sort) >&2; then
    echo "helm-test: the files of ${schemas} are not those of SHA256SUMS (see above); run make chart-schemas" >&2
    exit 1
  fi
  while read -r _ name; do
    cp -- "${schemas}/${name}" "${work_dir}/schemas/${name%.schema}.json"
  done < "${schemas}/SHA256SUMS"
fi
kubeconform=("${docker_cmd}" run --rm --network none --user "$(id -u):$(id -g)" -v "${work_dir}:/work:ro" "${KUBECONFORM_IMAGE}")
kubeconform_args=(-strict -summary -kubernetes-version "${KUBERNETES_SCHEMA_VERSION}" -schema-location '/work/schemas/{{.ResourceKind}}{{.KindSuffix}}.json')

status=0
fail() {
  echo "helm-test: $*" >&2
  status=1
}

validate_schemas() {
  local report="${work_dir}/kubeconform.out" result=0
  "${kubeconform[@]}" "${kubeconform_args[@]}" "$1" > "${report}" 2>&1 || result=1
  cat "${report}"
  if grep -q 'could not find schema' "${report}"; then
    echo "helm-test: ${schemas} has no schema for a kind above; run make chart-schemas and commit the result" >&2
  fi
  return "${result}"
}

# The namespace of a values file. The one of TEST ends in -test, which its gateway check requires.
namespace_of() {
  if [[ "$(basename "$1")" == values-test.yaml ]]; then
    echo user-service-test
  else
    echo default
  fi
}

for values in "${values_files[@]}"; do
  echo "helm-test: helm lint --strict with ${values}"
  "${helm[@]}" lint "${chart}" --strict --namespace "$(namespace_of "${values}")" --values "${values}" || status=1
done

echo "helm-test: a render without values fails"
if "${helm[@]}" template release "${chart}" > /dev/null 2>&1; then
  fail "the chart rendered without values: frontendBaseUrl, secret.existingSecret and vilna-service.image.digest are required"
fi
prod_values="${chart}/values-prod.yaml"
echo "helm-test: a render without frontendBaseUrl fails and names the key"
missing_output="$("${helm[@]}" template release "${chart}" --values "${prod_values}" --set frontendBaseUrl=null 2>&1 || true)"
if ! grep -q 'frontendBaseUrl' <<< "${missing_output}"; then
  fail "a render without frontendBaseUrl did not fail with the name of the key: ${missing_output}"
fi

echo "helm-test: helm unittest"
"${unittest[@]}" --strict /chart || status=1

forbidden='^kind: (StatefulSet|PersistentVolumeClaim|Cluster)$|^  volumeClaimTemplates:|persistentVolumeClaim:'
for values in "${values_files[@]}"; do
  echo "helm-test: render and kubeconform with ${values}"
  rendered="${work_dir}/$(basename "${values}")"
  if ! "${helm[@]}" template release "${chart}" --namespace "$(namespace_of "${values}")" --values "${values}" > "${rendered}"; then
    fail "helm template failed with ${values}"
    continue
  fi
  validate_schemas "/work/$(basename "${values}")" || status=1
  if grep -E "${forbidden}" "${rendered}"; then
    fail "${values}: the chart renders state (StatefulSet, PersistentVolumeClaim, volume claim or CNPG Cluster)"
  fi
done

echo "helm-test: every release names its hook Jobs anew, and the same release does not"
# The names of the hook Jobs in the TEST render of a chart directory; more arguments go to helm.
hook_jobs() {
  "${helm[@]}" template release "$1" --namespace user-service-test --values "${chart}/values-test.yaml" "${@:2}" | sed -n '/^kind: Job$/,/^spec:$/s/^  name: //p' | tr -d '"' | sort
}
# expect_renamed <what changed> <names before> <names after>
expect_renamed() {
  if [[ -z "$3" || "$(wc -l <<< "$2")" -ne "$(wc -l <<< "$3")" || -n "$(comm -12 <(echo "$2") <(echo "$3"))" ]]; then
    fail "not every hook Job has a new name after a change of $1: $3"
  fi
}
jobs="$(hook_jobs "${chart}")"
if [[ "$(sed -E 's/^release-user-service-(.*)-[0-9a-f]{10}$/\1/' <<< "${jobs}" | sort | xargs)" != "gate-client gate-k6-smoke gate-schemathesis gate-smoke gateway-check migrate" ]]; then
  fail "expected the Jobs migrate, gate-client, gateway-check and three lanes of the gate, each name with a hash, found: ${jobs}"
fi
if [[ "$(hook_jobs "${chart}")" != "${jobs}" ]]; then
  fail "the same release gives its hook Jobs other names"
fi
# The end of a long name is cut. The four Jobs of the gate then have the same beginning, and only the hash tells them apart.
# Kafka of the platform and the gateway check are off here: the library refuses the long name for both.
long_jobs="$(hook_jobs "${chart}" --set vilna-service.kafka.enabled=false --set vilna-service.gatewayCheck.enabled=false --set "fullnameOverride=$(printf 'n%.0s' {1..48})")"
if [[ "$(sort -u <<< "${long_jobs}" | grep -cE '^.{1,52}-[0-9a-f]{10}$')" -ne 5 ]]; then
  fail "expected five different names of at most 63 characters for a long release name, found: ${long_jobs}"
fi
expect_renamed "the image digest" "${jobs}" "$(hook_jobs "${chart}" --set "vilna-service.image.digest=sha256:$(printf '1%.0s' {1..64})")"
expect_renamed "a value" "${jobs}" "$(hook_jobs "${chart}" --set config.LOG_LEVEL=debug)"
# change <file of the chart> <sed command>: the chart in ${work_dir}/changed differs from the one of the repository in this file only.
change() {
  rm -rf -- "${work_dir}/changed"
  cp -R "${chart}" "${work_dir}/changed"
  sed "$2" "${chart}/$1" > "${work_dir}/changed/$1"
}
change Chart.yaml 's/^version: .*/version: 9.9.9/'
expect_renamed "the chart version" "${jobs}" "$(hook_jobs /work/changed)"
lanes='gate-(smoke|schemathesis|k6-smoke)'
change files/deployed-smoke/common.js '1s|$| // changed|'
expect_renamed "a script" "$(grep -E -- "-${lanes}-" <<< "${jobs}")" "$(hook_jobs /work/changed | grep -E -- "-${lanes}-")"
for template in migrate-job:migrate gate-client-job:gate-client "gate-jobs:${lanes}"; do
  change "templates/${template%%:*}.yaml.txt" 's/^  activeDeadlineSeconds: .*/  activeDeadlineSeconds: 7/'
  expect_renamed "the template ${template%%:*}" "$(grep -E -- "-${template#*:}-" <<< "${jobs}")" "$(hook_jobs /work/changed | grep -E -- "-${template#*:}-")"
done

echo "helm-test: every variable of docs/environment.md can be set"
list_of() {
  sed -n "/^{{- define \"user-service.$1\" -}}\$/{n;p;q}" "${chart}/templates/_helpers.tpl"
}
read -r -a reserved <<< "$(list_of reservedEnv)"
read -r -a secrets <<< "$(list_of secretEnv)"
documented="$(sed -n '/^## Service settings/,/^## Compose and local stack/p' docs/environment.md | sed -n "s/^| \`\\([A-Z][A-Z0-9_]*\\)\` |.*/\\1/p")"
if [[ -z "${documented}" ]]; then
  fail "docs/environment.md lists no service setting"
fi
for name in "${reserved[@]}" "${secrets[@]}"; do
  grep -qx "${name}" <<< "${documented}" || fail "the chart lists ${name} as managed or secret, and docs/environment.md does not document it"
done
{
  # Development: the rules that prod and test have on values (CORS_ALLOW_ORIGIN against frontendBaseUrl) would refuse the probe text.
  echo "appEnv: dev"
  echo "config:"
  while read -r name; do
    [[ -z "${name}" ]] && continue
    if [[ " ${reserved[*]} ${secrets[*]} " != *" ${name} "* ]]; then
      echo "  ${name}: probe"
    fi
  done <<< "${documented}"
} > "${work_dir}/probe-values.yaml"
"${helm[@]}" template release "${chart}" --values "${prod_values}" --values /work/probe-values.yaml --show-only templates/configmap.yaml.txt > "${work_dir}/probe.out" \
  || fail "the ConfigMap did not render with every documented setting"
while read -r name; do
  [[ -z "${name}" ]] && continue
  if [[ " ${reserved[*]} ${secrets[*]} " == *" ${name} "* ]]; then
    continue
  fi
  grep -q "^  ${name}: \"probe\"\$" "${work_dir}/probe.out" || fail "${name} did not reach the ConfigMap"
done <<< "${documented}"

echo "helm-test: the limits of the platform"
python3 scripts/service/test_platform_chart_check.py || status=1
python3 scripts/service/test_platform_readiness.py || status=1
python3 scripts/service/test_seal_values.py || status=1
scripts/service/chart-schemas-selftest.sh || status=1
checker="${work_dir}/platform_chart_admission.py"
if [[ -n "${PLATFORM_ADMISSION_CHECKER:-}" ]]; then
  cp -- "${PLATFORM_ADMISSION_CHECKER}" "${checker}"
elif ! curl --fail --silent --show-error --location --proto '=https' --retry 3 --max-time 60 --output "${checker}" \
  "https://raw.githubusercontent.com/VilnaCRM-Org/bootstrap-infrastructure/${ADMISSION_CHECKER_COMMIT}/scripts/platform_chart_admission.py"; then
  echo "helm-test: could not download the admission checker of the platform" >&2
  exit 2
fi
if ! sha256sum --check --strict --status <<< "${ADMISSION_CHECKER_SHA256}  ${checker}"; then
  echo "helm-test: the admission checker of the platform does not have the pinned sha256" >&2
  exit 1
fi
# Rendered as Argo CD renders them: the release name and the namespaces of the tenant.
for target in test:user-service-test prod:user-service; do
  env="${target%%:*}"
  rendered="${work_dir}/platform-${env}.yaml"
  if ! "${helm[@]}" template user-service "${chart}" --namespace "${target#*:}" --values "${chart}/values-${env}.yaml" > "${rendered}"; then
    fail "helm template failed for ${target}"
    continue
  fi
  python3 -I "${checker}" check - --namespace "${target#*:}" < "${rendered}" > "${work_dir}/findings" 2>&1 || true
  python3 scripts/service/platform-chart-check.py --env "${env}" --findings "${work_dir}/findings" < "${rendered}" || fail "the platform would refuse the render for ${env}"
done

if [[ "${status}" -eq 0 ]]; then
  echo "helm-test: the chart is valid"
else
  echo "helm-test: the chart has findings" >&2
fi
exit "${status}"
