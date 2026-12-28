#!/usr/bin/env bash
# The delivery contract: what a service must keep so that its releases stay tested and judged.
#
# Usage: scripts/validate-delivery-contract.sh [ROOT]     (default: the repository)
#
# Reads files only. ROOT/deploy/verify/layers.txt names the layers to check; only layer 1 exists:
#   - publish.yml publishes on a push to main through service-publish.yml of bootstrap-infrastructure,
#     pinned by commit, with deploy/chart, and not for a change of release.yaml alone;
#   - neither workflow is switched off with `if: false`, and publish.yml verifies the signature of
#     the commit that it calls (SIGNER_REF);
#   - service-ci.yml runs on pull_request_target only, calls service-ci.yml the same way and has no
#     job or step of its own;
#   - release.yaml is the placeholder or a record that names all of the release;
#   - in test and in prod the canary is judged (error rate, latency, restarts) before it is promoted.
# Exit status: 0 the contract holds; 1 it does not, one line per finding; 2 usage error.
set -euo pipefail

if [[ $# -gt 1 || "${1-}" == -* ]]; then
  echo "usage: scripts/validate-delivery-contract.sh [ROOT]" >&2
  exit 2
fi
root="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
if [[ ! -d "${root}" ]]; then
  echo "validate-delivery-contract: ${root} is not a directory" >&2
  exit 2
fi

status=0
finding() {
  echo "validate-delivery-contract: $*" >&2
  status=1
}

# The lines of a workflow without its comments.
code_of() {
  sed -E 's/(^|[[:space:]])#.*$//' "$1"
}

calls_pinned() {
  code_of "$1" | grep -qE "^[[:space:]]+uses:[[:space:]]+VilnaCRM-Org/bootstrap-infrastructure/\.github/workflows/$2@[0-9a-f]{40}[[:space:]]*\$"
}

# The events of a workflow, one a line. Only the block form is read: any other spelling of `on`
# prints `unreadable`, so that no event hides in a list or a flow mapping.
events_of() {
  code_of "$1" | awk '
    /^["\047]?on["\047]?[[:space:]]*:/ {
      seen++
      if ($0 !~ /^on:[[:space:]]*$/) bad = 1
      inside = 1; depth = 0; next
    }
    /^[^[:space:]]/ { inside = 0 }
    inside && /[^[:space:]]/ {
      match($0, /^ */)
      if (!depth) depth = RLENGTH
      if (RLENGTH > depth) next
      event = substr($0, depth + 1)
      if (RLENGTH < depth || event !~ /^[a-z_]+:/) { bad = 1; next }
      sub(/:.*$/, "", event)
      events = events event "\n"
    }
    END { if (bad || seen != 1) print "unreadable"; else printf "%s", events }
  '
}

# A job or a step that can never run switches the contract off without removing it.
never_runs() {
  code_of "$1" | grep -qE "(^|[{,[:space:]-])[\"']?if[\"']?[[:space:]]*:[[:space:]]*([>|]|[\"']?(\\$\\{\\{)?[[:space:]]*false([^A-Za-z0-9_]|$)|.*(&&[[:space:]]*false([^A-Za-z0-9_]|$)|false[[:space:]]*&&))"
}

check_publish() {
  local file=".github/workflows/publish.yml" code
  if [[ ! -f "${root}/${file}" ]]; then
    finding "${file} is missing: nothing publishes a release"
    return
  fi
  code="$(code_of "${root}/${file}")"
  calls_pinned "${root}/${file}" service-publish.yml || finding "${file}: must call service-publish.yml at a 40-character commit"
  grep -qE '^[[:space:]]+chart:[[:space:]]+deploy/chart[[:space:]]*$' <<<"${code}" || finding "${file}: must pass 'chart: deploy/chart'"
  # The input `target` names the registry; any value but the default publishes nothing.
  if grep -qE '^[[:space:]]+target:' <<<"${code}"; then
    finding "${file}: must not pass 'target'"
  fi
  grep -qE '^[[:space:]]+branches:[[:space:]]+\[main\][[:space:]]*$' <<<"${code}" || finding "${file}: must run on a push to main"
  grep -qE '^[[:space:]]+paths-ignore:[[:space:]]+\[deploy/chart/release\.yaml\][[:space:]]*$' <<<"${code}" ||
    finding "${file}: must ignore a change of deploy/chart/release.yaml alone (paths-ignore)"
  [[ "$(events_of "${root}/${file}")" == push ]] ||
    finding "${file}: may be started by a push only, written as an 'on:' block"
  if never_runs "${root}/${file}"; then
    finding "${file}: must not switch a job off with 'if: false'"
  fi
  local pinned signer
  pinned="$(sed -nE 's/^[[:space:]]+uses:[[:space:]]+.*service-publish\.yml@([0-9a-f]{40}).*/\1/p' <<<"${code}")"
  signer="$(sed -nE 's/^[[:space:]]+SIGNER_REF:[[:space:]]+["'\'']?([0-9a-f]{40})["'\'']?[[:space:]]*$/\1/p' <<<"${code}")"
  [[ -n "${signer}" && "${signer}" == "${pinned}" ]] ||
    finding "${file}: SIGNER_REF must be the commit of service-publish.yml that the file calls"
}

check_service_ci() {
  local file=".github/workflows/service-ci.yml"
  if [[ ! -f "${root}/${file}" ]]; then
    finding "${file} is missing: a pull request could write release.yaml"
    return
  fi
  calls_pinned "${root}/${file}" service-ci.yml || finding "${file}: must call service-ci.yml at a 40-character commit"
  [[ "$(events_of "${root}/${file}")" == pull_request_target ]] ||
    finding "${file}: must run on pull_request_target only, written as an 'on:' block"
  if never_runs "${root}/${file}"; then
    finding "${file}: must not switch a job off with 'if: false'"
  fi
  # It only calls: a step, a flow mapping or a second call could run what the pull request brings.
  local code others
  code="$(code_of "${root}/${file}" | sed 's/\${{[^}]*}}//g')"
  others="$(grep -E "(^|[{,[:space:]])[\"']?uses[\"']?[[:space:]]*:" <<<"${code}" |
    grep -cvE '/bootstrap-infrastructure/\.github/workflows/service-ci\.yml@[0-9a-f]{40}[[:space:]]*$' || true)"
  if [[ "${others}" != 0 ]] || grep -qE "[{}]|^[[:space:]]*(- )?[\"']?steps[\"']?[[:space:]]*:" <<<"${code}"; then
    finding "${file}: must hold no step, flow mapping or other call"
  fi
  if code_of "${root}/${file}" | grep -qE '^[[:space:]]*(- )?run:|actions/checkout|head\.sha|head\.ref|head_ref'; then
    finding "${file}: runs on pull_request_target, so it must not check out or run code of the pull request"
  fi
}

check_release_record() {
  local file="deploy/chart/release.yaml" name body
  if [[ ! -f "${root}/${file}" ]]; then
    finding "${file} is missing: it holds the release that runs"
    return
  fi
  name="$(sed -nE 's/^name:[[:space:]]+([^[:space:]#]+).*/\1/p' "${root}/deploy/chart/Chart.yaml" 2>/dev/null || true)"
  body="$(grep -v '^#' "${root}/${file}" || true)"
  local head="schemaVersion: 1"$'\n'"service: ${name}"
  local full="^${head}"$'\n''source-sha: "?[0-9a-f]{40}"?'$'\n''image:'$'\n''  digest: "?sha256:[0-9a-f]{64}"?'$'\n''chart:'$'\n''  version: "[^"]+"'$'\n''  digest: "?sha256:[0-9a-f]{64}"?$'
  if [[ "${body}" != "${head}" ]] && ! [[ "${body}" =~ ${full} ]]; then
    finding "${file}: must be the placeholder or a complete record of service '${name}'"
  fi
}

# Simple block YAML as "a.b.0.c=value" lines. Flow lists stay one value; anchors are not supported.
flatten() {
  awk '
    /^[[:space:]]*(#|$)/ { next }
    {
      match($0, /^ */); depth = RLENGTH
      line = substr($0, depth + 1)
      sub(/[[:space:]]+#.*$/, "", line)
      item = 0
      if (line ~ /^-( |$)/) { item = 1; sub(/^-[[:space:]]*/, "", line) }
      while (top > 0 && (at[top] > depth || (at[top] == depth && (!item || is_item[top])))) top--
      if (item) {
        parent = path(top)
        n = count[parent]++
        at[++top] = depth; key[top] = n; is_item[top] = 1
        depth += 2
        if (line == "") next
      }
      if (match(line, /^[^:]+:/)) {
        name = substr(line, 1, RLENGTH - 1)
        value = substr(line, RLENGTH + 1)
        sub(/^[[:space:]]+/, "", value)
        at[++top] = depth; key[top] = name; is_item[top] = 0
        if (value != "") { gsub(/^["\047]|["\047]$/, "", value); print path(top) "=" value; top-- }
      } else if (item) {
        print path(top) "=" line
      }
    }
    function path(n,   i, p) { p = ""; for (i = 1; i <= n; i++) p = p (i > 1 ? "." : "") key[i]; return p }
  ' "$1"
}

# The value an environment renders with: its own file wins over values.yaml.
effective() {
  local key="$1" found
  found="$(sed -n "s/^${key//./\\.}=//p" <<<"${environment_values}" | head -n 1)"
  [[ -n "${found}" ]] || found="$(sed -n "s/^${key//./\\.}=//p" <<<"${shared_values}" | head -n 1)"
  printf '%s' "${found}"
}

check_canary() {
  local file="deploy/chart/values-$1.yaml" shared="deploy/chart/values.yaml"
  if [[ ! -f "${root}/${file}" || ! -f "${root}/${shared}" ]]; then
    finding "${file} or ${shared} is missing"
    return
  fi
  local environment_values shared_values steps
  environment_values="$(flatten "${root}/${file}")"
  shared_values="$(flatten "${root}/${shared}")"
  [[ "$(effective vilna-service.analysis.enabled)" == true ]] || finding "${file}: analysis.enabled must be true"
  [[ "$(effective vilna-service.canary.trafficRouting.enabled)" == true ]] ||
    finding "${file}: canary.trafficRouting.enabled must be true"
  [[ "$(effective vilna-service.httpRoute.enabled)" == true ]] || finding "${file}: httpRoute.enabled must be true"
  awk -v rate="$(effective vilna-service.analysis.minRequestRate)" 'BEGIN { exit !(rate + 0 > 0) }' ||
    finding "${file}: analysis.minRequestRate must be above zero"

  # A list of the environment replaces the whole list of values.yaml.
  steps="$(grep '^vilna-service\.canary\.steps\.' <<<"${environment_values}" || true)"
  [[ -n "${steps}" ]] || steps="$(grep '^vilna-service\.canary\.steps\.' <<<"${shared_values}" || true)"
  # Per step: its weight, or the templates of its analysis. After the last weight all three must be judged.
  if ! awk -F= '
    { split($1, part, "."); step = part[4] + 0; if (step > last) last = step }
    $1 ~ /\.setWeight$/ { weight[step] = $2; if ($2 + 0 > 80) heavy = 1 }
    $1 ~ /\.analysis\.templates\.[0-9]+\.templateName$/ { judged[step] = judged[step] " " $2 " " }
    END {
      for (s = 0; s <= last; s++) {
        if (s in weight) { pending = 1; all = "" }
        all = all judged[s]
        if (index(all, " error-rate ") && index(all, " latency-p95 ") && index(all, " restarts ")) pending = 0
      }
      exit (pending || heavy || !length(weight))
    }' <<<"${steps}"; then
    finding "${file}: every canary weight must be at most 80 and followed by an analysis of error-rate, latency-p95 and restarts"
  fi
}

layers="deploy/verify/layers.txt"
if [[ ! -f "${root}/${layers}" ]]; then
  finding "${layers} is missing: it names the layers of the contract, at least 1"
else
  listed="$(sed 's/#.*//' "${root}/${layers}" | tr -s ' \t\r\n' ' ' | sed 's/^ //; s/ $//')"
  [[ " ${listed} " == *" 1 "* ]] || finding "${layers} must list layer 1"
  for layer in ${listed}; do
    [[ "${layer}" == 1 ]] || finding "${layers}: layer '${layer}' has no check; only layer 1 exists"
  done
fi
check_publish
check_service_ci
check_release_record
check_canary test
check_canary prod
exit "${status}"
