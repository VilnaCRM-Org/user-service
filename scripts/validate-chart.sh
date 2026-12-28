#!/usr/bin/env bash
# Validate the deploy chart: `make validate-chart`.
#
# Usage: scripts/validate-chart.sh [CHART_DIR]        (default deploy/chart)
#
# Steps: the chart name is the repository name; no secret sits in a values file; the chart is thin
# (scripts/check-thin-chart.sh); the pinned library has the digest of vilna-service.digest; helm lint;
# two renders per environment are identical; kubeconform; helm-unittest. Helm and kubeconform run in
# containers.
#
# The repository name is the last part of SERVICE_REPOSITORY, GITHUB_REPOSITORY or the URL of the
# remote `origin`, in this order.
#
# Environment:
#   DOCKER                    container engine (default docker)
#   HELM_DOCKER_ARGS          extra `docker run` arguments of the tool containers, for a host behind a
#                             TLS-inspecting proxy
#   VILNA_SERVICE_CHART_DIR   a local copy of the library chart for a host that cannot read the
#                             registry; the digest is then not compared, so CI refuses it
#   KUBECONFORM_BIN           a local kubeconform for a host that cannot pull the image
#   PLATFORM_ADMISSION_CHECKER  path to scripts/platform_chart_admission.py of bootstrap-infrastructure;
#                             runs the admission rules of the platform on every render
# Exit status: 0 the chart is valid; 1 a check failed; 2 usage error or a tool that could not run.
set -euo pipefail

# Helm and helm-unittest come in one image.
readonly HELM_IMAGE='helmunittest/helm-unittest:4.3.2-1.3.0@sha256:417b0cd795f7448a0489d4434997b032074a8c89268abc35f37a334621dd224e'
readonly KUBECONFORM_IMAGE='ghcr.io/yannh/kubeconform:v0.8.0@sha256:faffaf43f95aa6425306e1ab8d6fcad72acb9049158f38e574c085ea1ec0f64e'
readonly KUBERNETES_VERSION='1.34.0'
readonly CRD_SCHEMAS='https://raw.githubusercontent.com/datreeio/CRDs-catalog/949aa8790a8382b195262b7b0655f7c91989fb62/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json'
readonly ENVIRONMENTS=(local test prod)
# A render needs a digest; the release supplies the real one.
ANY_DIGEST="sha256:$(printf '1%.0s' {1..64})"
readonly ANY_DIGEST
readonly REGISTRY='ghcr.io/vilnacrm-org'

usage() {
  echo "usage: scripts/validate-chart.sh [CHART_DIR]" >&2
}
if [[ $# -gt 1 || "${1-}" == -* ]]; then
  usage
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
chart="${1:-${root}/deploy/chart}"
chart="${chart%/}"
for file in Chart.yaml Chart.lock vilna-service.digest values.yaml values-local.yaml values-test.yaml values-prod.yaml values.schema.json release.yaml; do
  if [[ ! -f "${chart}/${file}" ]]; then
    echo "validate-chart: ${chart}/${file} is missing" >&2
    exit 2
  fi
done

fail() {
  echo "validate-chart: $*" >&2
  exit 1
}

repository_name() {
  local url="${SERVICE_REPOSITORY:-${GITHUB_REPOSITORY:-}}"
  if [[ -z "${url}" ]]; then
    url="$(git -C "${root}" remote get-url origin 2>/dev/null || true)"
  fi
  url="${url%/}"
  url="${url%.git}"
  url="${url##*[/:]}"
  printf '%s' "${url,,}"
}

# First value of a key, at any depth, without quotes.
value_of() {
  sed -nE "s/^[[:space:]]*$1:[[:space:]]+[\"']?([^\"'#[:space:]]+)[\"']?.*/\\1/p" "$2" | head -n 1
}

name="$(repository_name)"
[[ -n "${name}" ]] || fail "no repository name: set SERVICE_REPOSITORY or GITHUB_REPOSITORY, or add the remote origin"
chart_name="$(value_of name "${chart}/Chart.yaml")"
[[ "${chart_name}" == "${name}" ]] ||
  fail "Chart.yaml name '${chart_name}' differs from the repository name '${name}'; rename the chart (docs/deployment.md)"
[[ "$(sed -n '/^vilna-service:/,$p' "${chart}/values.yaml" | sed -nE 's/^  name:[[:space:]]+([^[:space:]#]+).*/\1/p')" == "${name}" ]] ||
  fail "values.yaml: vilna-service.name must be '${name}'"
[[ "$(value_of repository "${chart}/values.yaml")" == "${REGISTRY}/${name}" ]] ||
  fail "values.yaml: image.repository must be '${REGISTRY}/${name}'"
[[ "$(value_of service "${chart}/release.yaml")" == "${name}" ]] || fail "release.yaml: service must be '${name}'"

# Values are public. A key that names a credential, or a URL with a password, does not belong here.
for file in "${chart}"/values*.yaml; do
  # The word ends the name: ACCESS_TOKEN_TTL is a setting, ACCESS_TOKEN is a credential.
  if grep -nE "^[[:space:]]*[\"']?[A-Z0-9_]*(PASSWORD|SECRET|TOKEN|CREDENTIALS?|_KEY|_KEY_[A-Z0-9]+|DATABASE_URL)[\"']?[[:space:]]*:" "${file}" ||
    grep -nE '://[^/[:space:]]*:[^/[:space:]]*@' "${file}"; then
    fail "${file}: looks like a secret; put it in the Secret ${name}-env, not in the chart"
  fi
done

"${root}/scripts/check-thin-chart.sh" "${chart}" || fail "the chart is not thin"

version="$(sed -n '/^dependencies:/,$p' "${chart}/Chart.yaml" | sed -nE 's/^[[:space:]]+version:[[:space:]]+([0-9]+\.[0-9]+\.[0-9]+)[[:space:]]*$/\1/p')"
locked="$(sed -nE 's/^[[:space:]]*(- )?version:[[:space:]]+([0-9.]+)[[:space:]]*$/\2/p' "${chart}/Chart.lock")"
[[ -n "${version}" && "${version}" == "${locked}" ]] ||
  fail "Chart.yaml must pin one exact vilna-service version and Chart.lock must hold the same"
digest="$(tr -d '[:space:]' <"${chart}/vilna-service.digest")"
[[ "${digest}" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "vilna-service.digest must hold one sha256 digest"

docker_cmd="${DOCKER:-docker}"
if ! command -v "${docker_cmd}" >/dev/null 2>&1; then
  echo "validate-chart: ${docker_cmd} is not available" >&2
  exit 2
fi
if [[ -n "${VILNA_SERVICE_CHART_DIR:-}" && -n "${CI:-}" ]]; then
  echo "validate-chart: VILNA_SERVICE_CHART_DIR skips the digest comparison and is refused in CI" >&2
  exit 2
fi

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
cp -R "${chart}" "${work}/chart"
rm -rf "${work}/chart/charts"
mkdir -p "${work}/chart/charts"

extra_args=()
if [[ -n "${HELM_DOCKER_ARGS:-}" ]]; then
  read -r -a extra_args <<<"${HELM_DOCKER_ARGS}"
fi
in_container=("${docker_cmd}" run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp ${extra_args[@]+"${extra_args[@]}"} -v "${work}:/work" -w /work)
helm() {
  "${in_container[@]}" --entrypoint helm "${HELM_IMAGE}" "$@"
}

if [[ -n "${VILNA_SERVICE_CHART_DIR:-}" ]]; then
  echo "validate-chart: using the local library ${VILNA_SERVICE_CHART_DIR}; its digest is NOT verified" >&2
  cp -R "${VILNA_SERVICE_CHART_DIR}" "${work}/chart/charts/vilna-service"
else
  pulled="$(helm pull "oci://${REGISTRY}/charts/vilna-service" --version "${version}" --destination /work/chart/charts 2>&1)" || {
    echo "${pulled}" >&2
    echo "validate-chart: could not pull the library chart" >&2
    exit 2
  }
  # A first run also pulls the Helm image, and the engine prints a `Digest:` line too: Helm's follows its `Pulled:` line.
  found="$(sed -nE '/^Pulled:/,$s/^Digest:[[:space:]]+(sha256:[0-9a-f]{64})$/\1/p' <<<"${pulled}")"
  [[ "${found}" == "${digest}" ]] ||
    fail "vilna-service ${version} has digest '${found}', vilna-service.digest says '${digest}'"
fi

kubeconform() {
  local args=(-strict -summary -kubernetes-version "${KUBERNETES_VERSION}" -schema-location default -schema-location "${CRD_SCHEMAS}")
  if [[ -n "${KUBECONFORM_BIN:-}" ]]; then
    "${KUBECONFORM_BIN}" "${args[@]}" "${work}/$1"
  else
    "${in_container[@]}" "${KUBECONFORM_IMAGE}" "${args[@]}" "/work/$1"
  fi
}

render() {
  local environment="$1" output="$2"
  shift 2
  helm template "${name}" chart --namespace "${name}-${environment}" --values "chart/values-${environment}.yaml" \
    --set "vilna-service.image.digest=${ANY_DIGEST}" "$@" >"${work}/${output}" ||
    fail "helm template failed for ${environment}"
}

extras=(--set migrate.enabled=true --set workers.outboxRelay.enabled=true --set workers.consume.enabled=true
  --set vilna-service.metrics.serviceMonitor.enabled=true)
for environment in "${ENVIRONMENTS[@]}"; do
  echo "validate-chart: ${environment}: lint, render, kubeconform"
  helm lint chart --strict --values "chart/values-${environment}.yaml" --set "vilna-service.image.digest=${ANY_DIGEST}" ||
    fail "helm lint failed for ${environment}"
  render "${environment}" "${environment}.yaml"
  render "${environment}" "${environment}.again.yaml"
  cmp -s "${work}/${environment}.yaml" "${work}/${environment}.again.yaml" || fail "two renders of ${environment} differ"
  # The extras are off by default; they must still render and validate.
  render "${environment}" "${environment}.extras.yaml" "${extras[@]}"
  for output in "${environment}.yaml" "${environment}.extras.yaml"; do
    "${root}/scripts/check-thin-chart.sh" "${work}/chart" "${work}/${output}" || fail "${output}: a forbidden object is rendered"
    kubeconform "${output}" || fail "kubeconform failed for ${output}"
    if [[ -n "${PLATFORM_ADMISSION_CHECKER:-}" ]]; then
      python3 -I "${PLATFORM_ADMISSION_CHECKER}" check "${work}/${output}" --namespace "${name}-${environment}" ||
        fail "the platform admission rules refuse ${output}"
    fi
  done
done

echo "validate-chart: helm unittest"
"${in_container[@]}" "${HELM_IMAGE}" --strict chart || fail "helm unittest failed"
echo "validate-chart: the chart is valid"
