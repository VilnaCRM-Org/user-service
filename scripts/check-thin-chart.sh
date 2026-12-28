#!/usr/bin/env bash
# Keep the deploy chart thin: every object comes from the library chart, apart from a few named extras.
#
# Usage: scripts/check-thin-chart.sh CHART_DIR [RENDERED_MANIFEST...]
#
# Checks the files of CHART_DIR/templates and, when given, the kinds of rendered manifests.
# Allowed template files: _helpers.tpl, _extras.tpl and the three include files all.yaml,
# migrate-job.yaml and workers.yaml (comment lines only; the include sits in a comment).
# A service chart holds no state and no cluster-wide or access object.
# Exit status: 0 no finding; 1 findings, one line each; 2 usage error.
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "usage: scripts/check-thin-chart.sh CHART_DIR [RENDERED_MANIFEST...]" >&2
  exit 2
fi
chart="${1%/}"
shift
if [[ ! -d "${chart}/templates" ]]; then
  echo "check-thin-chart: ${chart}/templates is not a directory" >&2
  exit 2
fi

include_files=(all.yaml migrate-job.yaml workers.yaml)
allowed_kinds='AnalysisTemplate|ConfigMap|Deployment|Gateway|HorizontalPodAutoscaler|HTTPRoute|Job|NetworkPolicy|PodDisruptionBudget|PrometheusRule|Rollout|Service|ServiceAccount|ServiceMonitor'
status=0
finding() {
  echo "check-thin-chart: $*" >&2
  status=1
}

# Every kind a file names must be on the allow-list; Secret, Role, Namespace, CRD and the like are not.
check_kinds() {
  local file="$1" kind
  # Block and flow mappings, with or without quotes around the key and the value.
  while read -r kind; do
    [[ "${kind}" =~ ^(${allowed_kinds})$ ]] || finding "${file}: kind ${kind} is not allowed in a service chart"
  done < <(grep -oE "(^[[:space:]]*(- )?|[{,][[:space:]]*)[\"']?kind[\"']?[[:space:]]*:[[:space:]]*[\"']?[A-Za-z]+" "${file}" |
    grep -oE '[A-Za-z]+$')
  if grep -qE "(^[[:space:]]*(- )?|[{,][[:space:]]*)[\"']?(hostPort[\"']?[[:space:]]*:|type[\"']?[[:space:]]*:[[:space:]]*[\"']?(NodePort|LoadBalancer))" "${file}"; then
    finding "${file}: hostPort, NodePort and LoadBalancer are not allowed; the entry is the edge"
  fi
}

while IFS= read -r file; do
  name="${file#"${chart}"/templates/}"
  case "${name}" in
    _helpers.tpl | _extras.tpl) check_kinds "${file}" ;;
    all.yaml | migrate-job.yaml | workers.yaml)
      if grep -qvE '^[[:space:]]*(#.*)?$' "${file}"; then
        finding "${file}: must hold only the include of a named template, inside a comment"
      fi
      ;;
    *) finding "${file}: not one of _helpers.tpl, _extras.tpl, ${include_files[*]}" ;;
  esac
done < <(find "${chart}/templates" -type f | LC_ALL=C sort)

if [[ -e "${chart}/crds" ]]; then
  finding "${chart}/crds: a service chart installs no CRD"
fi

for rendered in "$@"; do
  if [[ ! -f "${rendered}" ]]; then
    echo "check-thin-chart: ${rendered} does not exist" >&2
    exit 2
  fi
  check_kinds "${rendered}"
done

exit "${status}"
