#!/usr/bin/env bash
# Prove the hardening of the production image (story 15.1, NFR security).
#
# Usage: scripts/service/image-runtime-test.sh [image]
#
# The image is the argument, or $APP_IMAGE, or user-service-app:prod. Checks, each reported as ok or FAIL:
#   - the image runs as uid 10001 and exposes 8080 and 9090;
#   - the file system holds no shell, package manager, git, .env* file, *.pem file, setuid or setgid bit,
#     and no file capability;
#   - the file system holds no compiler or toolchain binary (cc, gcc, g++, clang, rustc, cargo, ld, as, make);
#   - starting a shell fails;
#   - with a read-only root a write to / fails as uid 10001 (`graphql-export --output /x`), and a write to the
#     in-memory /tmp works, so the failure is the root and not the command;
#   - the web check reports unhealthy when nothing listens, and the worker check follows its heartbeat file:
#     healthy when fresh, unhealthy when stale or missing;
#   - the web case that holds: in the isolated compose project of the load-test environment (the one that
#     scripts/with-load-test-stack.sh starts, on the image under test and with the backing services it needs) the
#     container reports healthy, its `healthcheck` subcommand exits 0 and `GET /ping` on the published port
#     answers 200 `pong`. It starts containers and publishes $LOAD_TEST_APP_PORT (default 18081) on the host.
# Environment: DOCKER (default docker); IMAGE_RUNTIME_WEB_STACK=0 skips the web case that needs the compose
#   project (an offline or port-constrained host); every other variable is read by with-load-test-stack.sh.
# Exit status: 0 every check holds; 1 a check failed; 2 usage error, image not found or docker missing.
set -euo pipefail

usage() {
  echo "usage: scripts/service/image-runtime-test.sh [image]" >&2
}

# --- the probe that runs inside the isolated environment ---------------------------------------------------------
# Internal mode: `with-load-test-stack.sh -- image-runtime-test.sh --probe-web` starts this script again, with the
# project running and API_HOST and API_PORT exported. Only this block runs then.
if [[ "${1:-}" == "--probe-web" ]]; then
  probe_failures=0
  project="${LOAD_TEST_PROJECT:?LOAD_TEST_PROJECT is not set}"
  root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
  compose() {
    docker compose -p "${project}" -f "${root}/docker-compose.yml" -f "${root}/docker-compose.load_test.override.yml" "$@"
  }
  if compose exec -T app /app/service healthcheck > /dev/null 2>&1; then
    echo "ok   the healthcheck subcommand exits 0 in the running web container"
  else
    echo "FAIL the healthcheck subcommand does not exit 0 in the running web container" >&2
    probe_failures=$((probe_failures + 1))
  fi
  # A plain TCP request: the host has no promise of curl.
  reply=""
  if exec 3<> "/dev/tcp/${API_HOST:-localhost}/${API_PORT:?API_PORT is not set}"; then
    printf 'GET /ping HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n' >&3
    reply="$(cat <&3 || true)"
    exec 3<&-
  fi
  if [[ "${reply}" == "HTTP/1.1 200"* && "${reply}" == *pong* ]]; then
    echo "ok   GET /ping on the published web port answers 200 pong"
  else
    echo "FAIL GET /ping on the published web port did not answer 200 pong (got '${reply%%$'\r'*}')" >&2
    probe_failures=$((probe_failures + 1))
  fi
  exit "$((probe_failures > 0 ? 1 : 0))"
fi

if [[ $# -eq 1 && ( "$1" == "-h" || "$1" == "--help" ) ]]; then
  usage
  exit 0
fi
if [[ $# -gt 1 ]]; then
  usage
  exit 2
fi

self_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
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
# Compilers, linkers and the toolchain stay in the builder stage: a regular file with one of these names is a leak.
compiler_tools='cc|c[+][+]|cpp|gcc|g[+][+]|clang|clang[+][+]|rustc|cargo|rustup|ld|ld[.]bfd|ld[.]gold|ld[.]lld|lld|mold|as|make|cc1|cc1plus|collect2|lto-wrapper'
found="$(awk -F/ -v re="^(${compiler_tools}|(gcc|g[+][+]|clang)-[0-9][0-9.]*|.*-(gcc|g[+][+]|ld|as))$" '$NF ~ re { print }' "${work}/names" | head -n 5 | paste -sd ' ' -)"
check "no compiler or toolchain binary: cc, gcc, g++, clang, rustc, cargo, ld, as, make (found '${found}')" test -z "${found}"
found="$(awk '$0 ~ /(^|\/)(\.cargo|\.rustup|rustlib)(\/|$)/ { print }' "${work}/names" | head -n 5 | paste -sd ' ' -)"
check "no cargo or rustup directory (found '${found}')" test -z "${found}"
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

# The web case that holds: the image runs with the backing services it needs and its web listener answers healthy.
web_stack() {
  APP_IMAGE="${image}" BUILD_IMAGE=0 "${self_dir}/../with-load-test-stack.sh" -- "${self_dir}/image-runtime-test.sh" --probe-web
}
if [[ "${IMAGE_RUNTIME_WEB_STACK:-1}" == "0" ]]; then
  echo "skip the healthy web case (IMAGE_RUNTIME_WEB_STACK=0)"
else
  check "the web listener answers healthy in the isolated environment" web_stack
fi

if [[ "${failures}" -ne 0 ]]; then
  echo "image-runtime-test: ${failures} check(s) failed for ${image}" >&2
  exit 1
fi
echo "image-runtime-test: every check holds for ${image}"
