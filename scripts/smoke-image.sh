#!/usr/bin/env bash
# Start a production image as the platform runs it and check that it answers.
#
# Usage: smoke-image.sh <image>
# The image must run as uid 65532. It is started with a read-only root, no capability and no new privileges next to
# a throw-away PostgreSQL of docker-compose.yml, and must answer `pong` on /ping, 204 on /api/health and 200 on
# /metrics of the management port. The
# architecture of the image is printed. Everything that was started is removed on every exit path.
# Environment: DOCKER (default docker).
# Exit status: 0 every check holds; 1 a check failed; 2 usage error, image or tool missing.
set -euo pipefail

[ $# -eq 1 ] && [ -n "$1" ] || { echo "Usage: smoke-image.sh <image>" >&2; exit 2; }
image=$1
docker_cmd=${DOCKER:-docker}
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project="smoke-image-$$"
app="${project}-app"

command -v "$docker_cmd" >/dev/null 2>&1 || { echo "smoke-image.sh: $docker_cmd is not available" >&2; exit 2; }
"$docker_cmd" image inspect "$image" >/dev/null 2>&1 || "$docker_cmd" pull "$image" >/dev/null ||
  { echo "smoke-image.sh: image $image not found" >&2; exit 2; }

fail() {
  echo "FAIL $1" >&2
  "$docker_cmd" logs "$app" >&2 2>&1 || true
  exit 1
}

user="$("$docker_cmd" image inspect --format '{{.Config.User}}' "$image")"
[ "${user%%:*}" = 65532 ] || { echo "FAIL the image must run as uid 65532, its user is '${user}'" >&2; exit 1; }
echo "ok   the image runs as user ${user}"
echo "ok   architecture $("$docker_cmd" image inspect --format '{{.Os}}/{{.Architecture}}' "$image")"

compose() {
  "$docker_cmd" compose --project-directory "$root" -p "$project" -f "$root/docker-compose.yml" \
    -f "$root/docker-compose.load_test.override.yml" "$@"
}

cleanup() {
  "$docker_cmd" rm --force "$app" >/dev/null 2>&1 || true
  compose down --volumes --remove-orphans >/dev/null 2>&1 || echo "smoke-image.sh: could not remove project $project" >&2
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

compose up --detach --wait database >/dev/null 2>&1 || { echo "smoke-image.sh: the database did not start" >&2; exit 1; }
database() { compose exec -T database printenv "$1"; }
url="postgres://$(database POSTGRES_USER):$(database POSTGRES_PASSWORD)@database:5432/$(database POSTGRES_DB)"

"$docker_cmd" run --detach --name "$app" --network "${project}_default" \
  --read-only --cap-drop ALL --security-opt no-new-privileges \
  --env DATABASE_URL="$url" --env APP_PORT=8081 --env MANAGEMENT_PORT=9090 \
  --publish 127.0.0.1::8081 --publish 127.0.0.1::9090 "$image" >/dev/null || fail "the container did not start"

# port_of <container port>: the host port that the container port is published on.
port_of() { "$docker_cmd" port "$app" "$1" | head -n 1 | sed 's/.*://'; }
public="$(port_of 8081)" || fail "the container stopped before its port was published"

# get <host port> <path>: the whole answer of one plain HTTP request; the host needs no HTTP client.
get() {
  { exec 3<>"/dev/tcp/127.0.0.1/$1"; } 2>/dev/null || return 0
  printf 'GET %s HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n' "$2" >&3
  timeout 10 cat <&3 || true
  exec 3<&-
}

reply=""
for _attempt in $(seq 1 30); do
  reply="$(get "$public" /ping)"
  [[ $reply != "HTTP/1.1 200"*pong ]] || break
  sleep 1
done
[[ $reply == "HTTP/1.1 200"*pong ]] || fail "/ping did not answer pong"
echo "ok   /ping answers pong"

[[ "$(get "$public" /api/health)" == "HTTP/1.1 204"* ]] || fail "/api/health did not answer 204"
echo "ok   /api/health answers 204"

management="$(port_of 9090)" || fail "the management port is not published"
[[ "$(get "$management" /metrics)" == "HTTP/1.1 200"*service_build_info* ]] || fail "/metrics did not answer 200"
echo "ok   /metrics answers 200 on the management port"
