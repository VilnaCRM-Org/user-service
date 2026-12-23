#!/usr/bin/env bash
# Check the observability pack (story 15.5): `make observability-lint`.
#
# Usage: scripts/service/observability-lint.sh [chart-dir]        (default deploy/helm/user-service)
#
# Steps:
#   1. render the PrometheusRule of the chart (values-prod.yaml, release `rel`, namespace `users`) with Helm and cut its
#      spec into a rule file;
#   2. `promtool check rules` on it, and `promtool test rules` on deploy/observability/tests/*.test.yaml;
#   3. every alert has a case in the tests, a runbook_url, and the runbook file in docs/runbooks/ named after the alert;
#   4. every `user_service_*` metric that a rule or a dashboard uses is in the metric catalogue of the code
#      (crates/shared/domain/src/metrics.rs);
#   5. every dashboard under deploy/observability/dashboards/ is valid JSON with the panels the story names, and the
#      chart renders it: files/dashboards/ of the chart is the same set of files, byte for byte, and each is in the
#      dashboard ConfigMap;
#   6. every alert carries a severity that the alert routing of the platform matches (alert-routing.py).
# Helm and promtool run in containers, so neither is needed on the host. Environment (each with the default below):
# HELM_UNITTEST_IMAGE (ships Helm, as in helm-test.sh), PROMTOOL_IMAGE (pinned by tag and digest), DOCKER, and
# HELM_TEST_DOCKER_ARGS (extra `docker run` arguments, for a host behind a TLS-inspecting proxy).
# Exit status: 0 the pack is valid; 1 a check failed; 2 usage error or a tool that could not run.
set -euo pipefail

if [[ $# -gt 1 || ( $# -eq 1 && ( "$1" == "-h" || "$1" == "--help" ) ) ]]; then
  echo "usage: scripts/service/observability-lint.sh [chart-dir]" >&2
  [[ $# -eq 1 && ( "$1" == "-h" || "$1" == "--help" ) ]] && exit 0
  exit 2
fi
chart="${1:-deploy/helm/user-service}"
chart="${chart%/}"

docker_cmd="${DOCKER:-docker}"
: "${HELM_UNITTEST_IMAGE:=helmunittest/helm-unittest:4.3.2-1.3.0@sha256:417b0cd795f7448a0489d4434997b032074a8c89268abc35f37a334621dd224e}"
: "${PROMTOOL_IMAGE:=quay.io/prometheus/prometheus:v3.5.0@sha256:63805ebb8d2b3920190daf1cb14a60871b16fd38bed42b857a3182bc621f4996}"
if ! command -v "${docker_cmd}" > /dev/null 2>&1; then
  echo "observability-lint: ${docker_cmd} is not available" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${root}"
if [[ ! -f "${chart}/Chart.yaml" ]]; then
  echo "observability-lint: ${chart} is not a chart directory (no Chart.yaml)" >&2
  exit 2
fi
obs=deploy/observability
runbooks=docs/runbooks
catalogue=crates/shared/domain/src/metrics.rs

work_dir="$(mktemp -d)" || { echo "observability-lint: could not create a temporary directory" >&2; exit 2; }
trap 'rm -rf "${work_dir}"' EXIT
# The templates end in .yaml.txt (see helm-test.sh); Helm renders them under that name.
extra_args=()
if [[ -n "${HELM_TEST_DOCKER_ARGS:-}" ]]; then
  read -r -a extra_args <<< "${HELM_TEST_DOCKER_ARGS}"
fi
user=(--user "$(id -u):$(id -g)" -e HOME=/tmp)
helm=("${docker_cmd}" run --rm "${user[@]}" "${extra_args[@]}" -v "${root}:/repo:ro" -w /repo --entrypoint helm "${HELM_UNITTEST_IMAGE}")
promtool=("${docker_cmd}" run --rm "${user[@]}" -v "${work_dir}:/work" -w /work --entrypoint promtool "${PROMTOOL_IMAGE}")

status=0
fail() {
  echo "observability-lint: $*" >&2
  status=1
}

echo "observability-lint: render the PrometheusRule"
if ! "${helm[@]}" template rel "${chart}" --namespace users --values "${chart}/values-prod.yaml" \
  --show-only templates/prometheusrule.yaml.txt > "${work_dir}/rendered.yaml"; then
  echo "observability-lint: helm could not render templates/prometheusrule.yaml.txt" >&2
  exit 2
fi
# The rule file is the spec of the object, moved two spaces to the left.
sed -n '/^spec:/,$p' "${work_dir}/rendered.yaml" | sed '1d; s/^  //' > "${work_dir}/user-service.rules.yaml"
# The same rules for a release with a long name, for tests/long-release.test.yaml.
"${helm[@]}" template users-production-eu-central-acct-a1 "${chart}" --namespace users --values "${chart}/values-prod.yaml" \
  --show-only templates/prometheusrule.yaml.txt | sed -n '/^spec:/,$p' | sed '1d; s/^  //' > "${work_dir}/long-release.rules.yaml" \
  || fail "helm could not render the rules of a long release name"
cp "${obs}"/tests/*.test.yaml "${work_dir}/"
# The dashboard panels that pick pods, for a release with an overridden name and one with the default names.
python3 scripts/service/dashboard-test.py "${obs}/dashboards/user-service-overview.json" "${work_dir}/dashboard.test.yaml" \
  || fail "scripts/service/dashboard-test.py could not write the test of the dashboard"

echo "observability-lint: promtool check rules"
"${promtool[@]}" check rules /work/user-service.rules.yaml || status=1

echo "observability-lint: promtool test rules"
for test_file in "${work_dir}"/*.test.yaml; do
  "${promtool[@]}" test rules "/work/$(basename "${test_file}")" || status=1
done

echo "observability-lint: every alert is routed"
python3 scripts/service/test_alert_routing.py > /dev/null 2>&1 || fail "the self-test of alert-routing.py fails"
python3 scripts/service/alert-routing.py "${work_dir}/user-service.rules.yaml" || status=1

echo "observability-lint: the chart ships the dashboards"
diff -r "${obs}/dashboards" "${chart}/files/dashboards" \
  || fail "${chart}/files/dashboards differs from ${obs}/dashboards; copy the files over"
if ! "${helm[@]}" template rel "${chart}" --namespace users --values "${chart}/values-prod.yaml" \
  --show-only templates/dashboards.yaml.txt > "${work_dir}/dashboards.yaml"; then
  fail "helm could not render templates/dashboards.yaml.txt"
fi
for dashboard in "${obs}"/dashboards/*.json; do
  grep -q "^  $(basename "${dashboard}"): |-\$" "${work_dir}/dashboards.yaml" || fail "the chart does not render $(basename "${dashboard}")"
done

echo "observability-lint: every alert has a test case, a runbook link and a runbook"
alerts="$(sed -n 's/^ *- alert: *//p' "${work_dir}/user-service.rules.yaml")"
[[ -n "${alerts}" ]] || fail "the rendered rules hold no alert"
while read -r alert; do
  [[ -z "${alert}" ]] && continue
  grep -q "alertname: ${alert}\$" "${work_dir}"/*.test.yaml || fail "${alert} has no case in ${obs}/tests/"
  [[ -f "${runbooks}/${alert}.md" ]] || fail "${alert} has no runbook ${runbooks}/${alert}.md"
  grep -q "runbook_url: .*/${alert}\.md\$" "${work_dir}/user-service.rules.yaml" || fail "${alert} has no runbook_url that ends in ${alert}.md"
done <<< "${alerts}"
for runbook in "${runbooks}"/*.md; do
  name="$(basename "${runbook}" .md)"
  [[ "${name}" == "README" ]] && continue
  grep -qx "${name}" <<< "${alerts}" || fail "${runbook} belongs to no alert"
done

echo "observability-lint: every metric is in the catalogue of the code"
known="$(grep -oE '"user_service_[a-z_]+"' "${catalogue}" | tr -d '"' | sort -u)"
[[ -n "${known}" ]] || fail "no metric name found in ${catalogue}"
used="$({ cat "${work_dir}/user-service.rules.yaml" "${obs}"/dashboards/*.json; } | grep -oE 'user_service_[a-z_]+' | sort -u)"
while read -r metric; do
  [[ -z "${metric}" ]] && continue
  grep -qx "${metric}" <<< "${known}" || fail "${metric} is used by a rule or a dashboard and is not exported by the service"
done <<< "${used}"

echo "observability-lint: the dashboards"
python3 - "${obs}/dashboards" << 'PY' || status=1
import json, pathlib, sys

required = ["request rate", "errors", "sign-in", "outbox", "consumer", "mail", "restart"]
bad = False
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.json")):
    dashboard = json.loads(path.read_text())
    if not dashboard.get("uid") or not dashboard.get("title") or not dashboard.get("panels"):
        print(f"{path}: uid, title and panels are required")
        bad = True
    titles = " | ".join(panel.get("title", "") for panel in dashboard["panels"]).lower()
    for panel in dashboard["panels"]:
        if panel.get("type") not in ("row", "text") and not panel.get("targets"):
            print(f"{path}: panel {panel.get('title')!r} has no query")
            bad = True
    for word in required:
        if word not in titles:
            print(f"{path}: no panel is titled with {word!r}")
            bad = True
    print(f"{path}: {len(dashboard['panels'])} panels")
sys.exit(1 if bad else 0)
PY

if [[ "${status}" -eq 0 ]]; then
  echo "observability-lint: the observability pack is valid"
else
  echo "observability-lint: the observability pack has findings" >&2
fi
exit "${status}"
