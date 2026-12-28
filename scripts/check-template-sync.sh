#!/usr/bin/env bash
# Dry run of the template sync into a service (Story 12.6): nothing remote is read or written.
#
# Usage: scripts/check-template-sync.sh SERVICE_CHECKOUT [TEMPLATE_CHECKOUT]
#
# Clones both checkouts into a temporary directory (commits only, no uncommitted change) and repeats
# there the git steps of src/sync_template.sh of the pinned AndreasAugustin/actions-template-sync
# v2.6.0. It checks that:
#   1. the ignore list of the service has every `deploy/` line of the template;
#   2. the first sync brings every file that is not ignored and changes no ignored one;
#   3. provision-service-files.sh then creates the service-owned files;
#   4. a second sync brings a change of the chart templates and the Dockerfile, and leaves the
#      values, the sealed files and release.yaml as the service has them.
#
# ADD_IGNORES=1 adds the missing `deploy/` lines in the copy and goes on, as the sync guides ask for.
# KEEP_DIR=<new directory> keeps the two copies for a look at the result.
# The script runs provision-service-files.sh of TEMPLATE_CHECKOUT, and git runs with your own settings
# and hooks, so pass only checkouts that you trust.
# Exit status: 0 the sync does what the guides say; 1 it does not; 2 usage error.
set -euo pipefail

usage() {
  echo "usage: scripts/check-template-sync.sh SERVICE_CHECKOUT [TEMPLATE_CHECKOUT]" >&2
  exit 2
}
say() { printf 'check-template-sync: %s\n' "$*"; }
fail() {
  say "$*" >&2
  exit 1
}

[ $# -ge 1 ] && [ $# -le 2 ] && [ -n "$1" ] || usage
service_source=$1
template_source=${2:-$(cd "$(dirname "$0")/.." && pwd)}
for checkout in "${service_source}" "${template_source}"; do
  git -C "${checkout}" rev-parse --verify --quiet 'HEAD^{commit}' >/dev/null || {
    say "${checkout} is not a git checkout with a commit" >&2
    exit 2
  }
done

# One order for `sort` and `comm`, whatever the language of the user is.
export LC_ALL=C
# A path of this computer is the only place that git may read from or write to.
export GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0
# A git hook sets these for its own repository.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_PREFIX

if [ -n "${KEEP_DIR:-}" ]; then
  mkdir "${KEEP_DIR}" || exit 2
  work=$(cd "${KEEP_DIR}" && pwd)
else
  work=$(mktemp -d)
  trap 'rm -rf "${work}"' EXIT
fi
template="${work}/template"
service="${work}/service"

copy() {
  git clone --quiet --no-hardlinks "$(git -C "$1" rev-parse --show-toplevel)" "$2" 2>/dev/null ||
    fail "cannot copy $1"
  git -C "$2" remote remove origin
  git -C "$2" config user.name 'Template sync dry run'
  git -C "$2" config user.email 'dry-run@example.invalid'
  git -C "$2" config commit.gpgsign false
  # As the entrypoint of the action does.
  git -C "$2" config pull.rebase false
  # A `pull.ff = only` of the user would refuse the pull.
  git -C "$2" config pull.ff true
}
commit() { git -C "$1" add --all && git -C "$1" commit --quiet --allow-empty --message "$2"; }

# This script and the provisioning write to these paths; a link would lead them out of the copy.
refuse_links() {
  local links
  links=$(git -C "$1" ls-files --stage -- .templatesyncignore Dockerfile deploy | awk '$1 == 120000' | cut -f 2-)
  [ -z "${links}" ] || fail "these paths of the $2 are symbolic links; replace them by files:"$'\n'"${links}"
}

copy "${template_source}" "${template}"
copy "${service_source}" "${service}"
refuse_links "${template}" template
refuse_links "${service}" service
ignore="${service}/.templatesyncignore"
[ -s "${ignore}" ] || fail "the service has no .templatesyncignore at its root; add it before the first sync"
[ ! -e "${service}/.github/.templatesyncignore" ] ||
  fail ".github/.templatesyncignore of the service takes the place of the file at the root; remove it"

# The same reading of the list as handle_templatesyncignore of the action: xargs splits a line at its
# blanks and takes off the quotes. One path per line.
entries() { tr -d '\r' <"$1" | sed '/^[[:blank:]]*#/d;s/#.*//' | awk NF | xargs -r printf '%s\n'; }
entries "${ignore}" >/dev/null || fail "the action cannot read .templatesyncignore of the service; look for a lone quote"

missing=$(comm -23 <(entries "${template}/.templatesyncignore" | sort -u) \
  <(entries "${ignore}" | sort -u))
missing_deploy=$(grep '^deploy/' <<<"${missing}" || true)
missing_other=$(grep -v '^deploy/' <<<"${missing}" || true)
if [ -n "${missing_other}" ]; then
  say "only the template ignores these paths, so the sync brings its version of them:"
  printf '%s\n' "${missing_other}"
fi
if [ -n "${missing_deploy}" ]; then
  say "the .templatesyncignore of the service lacks these lines:"
  printf '%s\n' "${missing_deploy}"
  [ "${ADD_IGNORES:-}" = 1 ] ||
    fail "add them before the first sync (TEMPLATE_SYNC_APP.md, TEMPLATE_SYNC_PAT.md), or try with ADD_IGNORES=1"
  last_byte=$(tail -c 1 "${ignore}")
  printf '%s%s\n' "${last_byte:+$'\n'}" "${missing_deploy}" >>"${ignore}"
  commit "${service}" 'add the ignore lines'
fi

ignored=()
# pull, restore_templatesyncignore_file, `git add .`, handle_templatesyncignore and the commit.
sync() {
  local before entry differ
  local -a others=()
  ignored=()
  before=$(git -C "${service}" rev-parse HEAD)
  while IFS= read -r entry; do
    ignored+=("${entry}")
    others+=(":(exclude)${entry}")
  done < <(entries "${ignore}")

  git -C "${service}" pull --quiet "${template}" --tags --allow-unrelated-histories --squash \
    --strategy=recursive -X theirs HEAD >"${work}/pull.log" 2>&1 || true
  # `reset` names the paths with a conflict; `add` then takes them as they are in the working tree.
  git -C "${service}" reset --quiet -- .templatesyncignore >>"${work}/pull.log"
  git -C "${service}" checkout --quiet -- .templatesyncignore
  git -C "${service}" add .
  git -C "${service}" reset --quiet -- "${ignored[@]}"
  git -C "${service}" clean --quiet -df
  git -C "${service}" checkout --quiet -- .
  commit "${service}" "$1"

  differ=$(git -C "${service}" diff --no-renames --name-only "${before}" HEAD -- "${ignored[@]}")
  [ -z "${differ}" ] || fail "$1 changed ignored paths:"$'\n'"${differ}"
  # The sync deletes nothing, but git moves a file of the service aside for a directory of the template.
  differ=$(git -C "${service}" diff --no-renames --name-only --diff-filter=D "${before}" HEAD)
  [ -z "${differ}" ] || fail "$1 removed or renamed these files of the service:"$'\n'"${differ}"
  # The objects of the template came with the pull. A path that git could not merge, or merged with
  # conflict markers, differs from the template and shows up here too. The same content with another file
  # mode is no difference: git keeps the mode of the service.
  differ=$(git -C "${service}" diff --no-renames --raw --abbrev=40 --diff-filter=DMT \
    "$(git -C "${template}" rev-parse HEAD)" HEAD -- . "${others[@]}" | awk '$3 != $4' | cut -f 2-) || {
    cat "${work}/pull.log" >&2
    fail "$1: the pull brought nothing"
  }
  [ -z "${differ}" ] || {
    cat "${work}/pull.log" >&2
    fail "$1 did not bring these paths of the template:"$'\n'"${differ}"
  }
  say "$1: $(git -C "${service}" diff --no-renames --name-only --diff-filter=A "${before}" HEAD | wc -l | tr -d ' ') new and" \
    "$(git -C "${service}" diff --no-renames --name-only --diff-filter=MT "${before}" HEAD | wc -l | tr -d ' ') changed files, no ignored path"
}

sync 'first sync'
replaced=$(git -C "${service}" diff --no-renames --name-only --diff-filter=M HEAD~1 HEAD -- deploy)
if [ -n "${replaced}" ]; then
  say "the first sync replaces these deploy files of the service by those of the template:"
  printf '%s\n' "${replaced}"
fi

# The sync deletes nothing, so what the template deleted earlier stays in the service.
stale=$(comm -12 \
  <(git -C "${template}" log --no-renames --diff-filter=D --format= --name-only | sort -u) \
  <(git -C "${service}" ls-files | sort) |
  comm -23 - <(git -C "${template}" ls-files | sort))
if [ -n "${stale}" ]; then
  say "the template deleted these files; the sync keeps them, so delete them by hand:"
  printf '%s\n' "${stale}"
fi

name=${SERVICE_REPOSITORY:-$(git -C "${service_source}" remote get-url origin 2>/dev/null || true)}
SERVICE_REPOSITORY=${name:-$(basename "$(cd "${service_source}" && pwd)")} \
  sh "${template}/scripts/provision-service-files.sh" "${template}" "${service}" >"${work}/provision.log" || {
  cat "${work}/provision.log" >&2
  fail "provision-service-files.sh failed; set SERVICE_REPOSITORY"
}
absent=
while IFS= read -r file; do
  [ -f "${service}/${file}" ] || absent+=$'\n'"${file}"
done < <(entries "${template}/.templatesyncignore" | grep '^deploy/' |
  (cd "${template}" && tr '\n' '\0' | xargs -0 git -c core.quotePath=false ls-files --))
[ -z "${absent}" ] || fail "provision-service-files.sh did not create:${absent}"
say "provision-service-files: $(wc -l <"${work}/provision.log" | tr -d ' ') files created"
commit "${service}" 'provision the service-owned files'

# The second round: the template changes three files, the service has its own values.
incoming=(deploy/chart/templates/all.yaml Dockerfile)
owned=(deploy/chart/values-test.yaml deploy/chart/release.yaml deploy/chart/sealed/test/example.yaml)
for file in "${incoming[@]}" deploy/chart/values-test.yaml; do
  echo '# changed by the template' >>"${template}/${file}"
done
commit "${template}" 'change the template'
mkdir -p "${service}/deploy/chart/sealed/test"
for file in "${owned[@]}"; do
  echo '# changed by the service' >>"${service}/${file}"
done
commit "${service}" 'change the service'
sync 'second sync'
ignored_files=$(git -C "${service}" ls-files -- "${ignored[@]}")
for file in "${incoming[@]}"; do
  if grep -Fqx -- "${file}" <<<"${ignored_files}"; then
    say "the service ignores ${file}: apply every change of the template to it by hand"
    continue
  fi
  [ "$(tail -n 1 "${service}/${file}")" = '# changed by the template' ] || fail "the second sync did not bring ${file}"
done
for file in "${owned[@]}"; do
  [ "$(tail -n 1 "${service}/${file}")" = '# changed by the service' ] || fail "the second sync changed ${file}"
done
say "the values, the sealed file and release.yaml of the service are unchanged"
[ -z "${KEEP_DIR:-}" ] || say "the copies are in ${work}"
