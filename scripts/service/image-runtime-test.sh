#!/usr/bin/env bash
# Prove the hardening of the production image (story 15.1, NFR security).
#
# Usage: scripts/service/image-runtime-test.sh [image]
#
# The image is the argument, or $APP_IMAGE, or user-service-app:prod. Checks, each reported as ok or FAIL:
#   - the image runs as uid 10001 and exposes 8080 and 9090;
#   - the file system holds no shell, package manager, git, .env* file, *.pem file, setuid or setgid bit,
#     and no file capability;
#   - starting a shell fails;
#   - with a read-only root a write to / fails as uid 10001 (`graphql-export --output /x`), and a write to the
#     in-memory /tmp works, so the failure is the root and not the command;
#   - the web check reports unhealthy when nothing listens, and the worker check follows its heartbeat file:
#     healthy when fresh, unhealthy when stale or missing.
# Environment: DOCKER (default docker).
# Exit status: 0 every check holds; 1 a check failed; 2 usage error, image not found or docker missing.
set -euo pipefail

usage() {
  echo "usage: scripts/service/image-runtime-test.sh [image]" >&2
}

if [[ $# -eq 1 && ( "$1" == "-h" || "$1" == "--help" ) ]]; then
  usage
  exit 0
fi
if [[ $# -gt 1 ]]; then
  usage
  exit 2
fi

image="${1:-${APP_IMAGE:-user-service-app:prod}}"
docker_cmd="${DOCKER:-docker}"
uid=10001

if ! command -v "${docker_cmd}" > /dev/null 2>&1; then
  echo "image-runtime-test: ${docker_cmd} is not available" >&2
  exit 2
fi
if ! "${docker_cmd}" image inspect "${image}" > /dev/null 2>&1; then
  echo "image-runtime-test: image ${image} not found" >&2
  exit 2
fi

work="$(mktemp -d)"
container=""
cleanup() {
  if [[ -n "${container}" ]]; then
    "${docker_cmd}" rm --force "${container}" > /dev/null 2>&1 || true
  fi
  rm -rf "${work}"
}
trap cleanup EXIT

failures=0
pass() { echo "ok   ${1}"; }
fail() { echo "FAIL ${1}" >&2; failures=$((failures + 1)); }
# check <description> <command...>: the command's success is the proof.
check() {
  local description="$1"
  shift
  if "$@"; then pass "${description}"; else fail "${description}"; fi
}
# check_fails <description> <command...>: the command's failure is the proof.
check_fails() {
  local description="$1"
  shift
  if "$@"; then fail "${description}"; else pass "${description}"; fi
}

# --- identity and ports ------------------------------------------------------------------------------------------
user="$("${docker_cmd}" image inspect --format '{{.Config.User}}' "${image}")"
check "the image runs as uid ${uid} (user is '${user}')" test "${user}" = "${uid}:${uid}"
# The Go template is not shell: its $p is for docker.
# shellcheck disable=SC2016
ports="$("${docker_cmd}" image inspect --format '{{range $p, $_ := .Config.ExposedPorts}}{{$p}} {{end}}' "${image}" | tr ' ' '\n' | sort | grep -v '^$' | paste -sd ' ' -)"
check "the image exposes exactly 8080 and 9090 (exposes '${ports}')" test "${ports}" = "8080/tcp 9090/tcp"
env_ports="$("${docker_cmd}" image inspect --format '{{range .Config.Env}}{{println .}}{{end}}' "${image}" | grep -E '^APP_(MANAGEMENT_)?PORT=' | sort | paste -sd ' ' -)"
check "the service listens on 8080 and 9090 (env '${env_ports}')" test "${env_ports}" = "APP_MANAGEMENT_PORT=9090 APP_PORT=8080"

# --- content of the file system ----------------------------------------------------------------------------------
container="$("${docker_cmd}" create "${image}")"
"${docker_cmd}" export "${container}" > "${work}/rootfs.tar"
"${docker_cmd}" rm --force "${container}" > /dev/null
container=""
tar -tf "${work}/rootfs.tar" > "${work}/names"
tar -tvf "${work}/rootfs.tar" > "${work}/listing"

check "the export holds the binary app/service" grep -q -x -F 'app/service' "${work}/names"
# Basenames of the forbidden executables, one list per kind.
forbidden_tools='sh|bash|dash|ash|zsh|ksh|csh|busybox|apt|apt-get|apt-cache|dpkg|apk|yum|dnf|rpm|pip|pip3|npm|git|curl|wget'
found="$(awk -F/ -v re="^(${forbidden_tools})$" '$NF ~ re { print }' "${work}/names" | head -n 5 | paste -sd ' ' -)"
check "no shell, package manager, git, curl or wget (found '${found}')" test -z "${found}"
found="$(awk -F/ '$NF ~ /^\.env($|\.)/ { print }' "${work}/names" | head -n 5 | paste -sd ' ' -)"
check "no .env file (found '${found}')" test -z "${found}"
found="$(awk -F/ '$NF ~ /\.pem$/ { print }' "${work}/names" | head -n 5 | paste -sd ' ' -)"
check "no .pem file (found '${found}')" test -z "${found}"
# The mode column of `tar -tv` is `-rwsr-xr-x`: an s or S in position 4 or 7 is a setuid or setgid bit.
found="$(awk 'substr($1, 4, 1) ~ /[sS]/ || substr($1, 7, 1) ~ /[sS]/ { print $NF }' "${work}/listing" | head -n 5 | paste -sd ' ' -)"
check "no setuid or setgid file (found '${found}')" test -z "${found}"
# A file capability is the extended attribute security.capability, which tar records in a PAX header.
check_fails "no file capability" grep -a -q "security.capability" "${work}/rootfs.tar"
# Nothing but the binary is writable by the service user: / is owned by root and no directory but the three empty ones of the base image (/tmp, /var/tmp, /var/lock) is
# world-writable.
found="$(awk '$1 ~ /^d/ && substr($1, 9, 1) == "w" { print $NF }' "${work}/listing" | { grep -v -x -F -e 'tmp/' -e 'var/tmp/' -e 'var/lock/' || true; } | head -n 5 | paste -sd ' ' -)"
check "no world-writable directory except /tmp, /var/tmp and /var/lock (found '${found}')" test -z "${found}"

# --- behaviour of a container ------------------------------------------------------------------------------------
shell_start() { "${docker_cmd}" run --rm --entrypoint /bin/sh "${image}" -c true > /dev/null 2>&1; }
check_fails "a shell cannot be started" shell_start

readonly_run() {
  "${docker_cmd}" run --rm --read-only --cap-drop ALL --security-opt no-new-privileges "$@"
}
write_root() { readonly_run "${image}" graphql-export --output /x > /dev/null 2>&1; }
check_fails "touching /x fails on a read-only root" write_root
write_tmp() { readonly_run --tmpfs "/tmp:uid=${uid},gid=${uid}" "${image}" graphql-export --output /tmp/x > /dev/null 2>&1; }
check "the same write to the in-memory /tmp succeeds, so the root is what refuses" write_tmp
write_root_rw() { "${docker_cmd}" run --rm "${image}" graphql-export --output /x > /dev/null 2>&1; }
check_fails "uid ${uid} cannot write / even when the root is writable" write_root_rw

# Health checks. The web check asks /ping: nothing listens in a bare container, so it is unhealthy.
web_check() { readonly_run "${image}" healthcheck > /dev/null 2>&1; }
check_fails "the web check is unhealthy when nothing answers on 8080" web_check

# The worker check reads the age of a heartbeat file. The file is a bind mount, created by the host.
chmod 0755 "${work}"
heartbeat="${work}/heartbeat"
worker_check() {
  readonly_run -v "${heartbeat}:/run/heartbeat:ro" -e WORKER_HEARTBEAT_FILE=/run/heartbeat \
    -e WORKER_HEARTBEAT_MAX_AGE_SECONDS=60 --entrypoint /app/service "${image}" healthcheck --worker > /dev/null 2>&1
}
worker_check_missing() {
  readonly_run -e WORKER_HEARTBEAT_FILE=/tmp/none --entrypoint /app/service "${image}" healthcheck --worker > /dev/null 2>&1
}
touch "${heartbeat}"
chmod 0644 "${heartbeat}"
check "the worker check is healthy when the heartbeat is fresh" worker_check
touch -d '10 minutes ago' "${heartbeat}"
check_fails "the worker check is unhealthy when the heartbeat is stale" worker_check
check_fails "the worker check is unhealthy when the heartbeat file is missing" worker_check_missing

if [[ "${failures}" -ne 0 ]]; then
  echo "image-runtime-test: ${failures} check(s) failed for ${image}" >&2
  exit 1
fi
echo "image-runtime-test: every check holds for ${image}"
