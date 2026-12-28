#!/usr/bin/env bash
# Every image the repository builds from or runs must exist for both linux/amd64 and linux/arm64.
#
# Usage: scripts/check-base-images.sh [FILE...]
#
# FILE is a Dockerfile or a compose file (name *.yml or *.yaml); by default every Dockerfile and
# docker-compose*.yml of the repository root. Stage names, `scratch` and the images that the compose
# file builds itself are skipped. DOCKER overrides the container engine.
# Exit status: 0 all images have both platforms; 1 one lacks a platform; 2 usage or an image that
# cannot be inspected.
set -euo pipefail

docker_cmd="${DOCKER:-docker}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ $# -gt 0 ]]; then
  files=("$@")
else
  shopt -s nullglob
  files=("${root}"/Dockerfile "${root}"/docker-compose*.yml)
fi

# Replaces ${NAME:-default} and ${NAME} (with the ARG defaults in $2, "name=value" lines) in $1.
expand() {
  local text="$1" defaults="$2" match name fallback value
  while [[ "${text}" =~ \$\{([A-Za-z_][A-Za-z0-9_]*)(:?-([^}]*))?\} ]]; do
    match="${BASH_REMATCH[0]}" name="${BASH_REMATCH[1]}" fallback="${BASH_REMATCH[3]}"
    value="$(sed -n "s/^${name}=//p" <<<"${defaults}" | head -n 1)"
    text="${text//"${match}"/"${value:-${fallback}}"}"
  done
  printf '%s' "${text}"
}

dockerfile_images() {
  local file="$1" defaults stages reference
  defaults="$(sed -nE 's/^ARG[[:space:]]+([A-Za-z_][A-Za-z0-9_]*)=["'\'']?([^"'\''[:space:]]*).*/\1=\2/p' "${file}")"
  stages="$(sed -nE 's/^FROM[[:space:]].*[[:space:]][Aa][Ss][[:space:]]+([^[:space:]]+).*/\1/p' "${file}")"
  sed -nE 's/^FROM[[:space:]]+(--platform=[^[:space:]]+[[:space:]]+)?([^[:space:]]+).*/\2/p' "${file}" |
    while read -r reference; do
      reference="$(expand "${reference}" "${defaults}")"
      [[ "${reference}" == scratch ]] || grep -qxF "${reference}" <<<"${stages}" || echo "${reference}"
    done
}

# The `image:` of every mapping that has no `build:` next to it (a built image is not pulled).
compose_images() {
  awk '
    function flush(depth,   i) {
      for (i in image) if (i + 0 >= depth) { if (!(i in built)) print image[i]; delete image[i] }
      for (i in built) if (i + 0 >= depth) delete built[i]
    }
    /^[[:space:]]*(#|$)/ { next }
    {
      match($0, /^ */); depth = RLENGTH
      line = substr($0, depth + 1)
      flush(depth + 1)
      if (line !~ /^(image|build):/) next
      if (line ~ /^build:/) { built[depth] = 1; next }
      sub(/^image:[[:space:]]*/, "", line); gsub(/["\047]|[[:space:]]+#.*$/, "", line)
      image[depth] = line
    }
    END { flush(0) }
  ' "$1" | while read -r reference; do
    expand "${reference}" ""
    echo
  done
}

images=()
for file in "${files[@]}"; do
  if [[ ! -f "${file}" ]]; then
    echo "check-base-images: ${file} does not exist" >&2
    exit 2
  fi
  case "${file}" in
    *.yml | *.yaml) found="$(compose_images "${file}")" ;;
    *) found="$(dockerfile_images "${file}")" ;;
  esac
  while read -r reference; do
    [[ -z "${reference}" ]] || images+=("${reference}")
  done <<<"${found}"
done
if [[ ${#images[@]} -eq 0 ]]; then
  echo "check-base-images: no image found, so nothing was proven" >&2
  exit 2
fi

status=0
while read -r reference; do
  # An image index lists its platforms; a single-platform manifest has none and lacks both.
  if ! platforms="$("${docker_cmd}" buildx imagetools inspect --format \
    '{{range .Manifest.Manifests}}{{.Platform.OS}}/{{.Platform.Architecture}}{{println}}{{end}}' "${reference}")"; then
    platforms=""
    if ! "${docker_cmd}" buildx imagetools inspect --raw "${reference}" >/dev/null; then
      echo "check-base-images: cannot inspect ${reference}" >&2
      exit 2
    fi
  fi
  for platform in linux/amd64 linux/arm64; do
    if ! grep -qxF "${platform}" <<<"${platforms}"; then
      echo "check-base-images: ${reference} has no ${platform}" >&2
      status=1
    fi
  done
  [[ "${status}" -ne 0 ]] || echo "check-base-images: ${reference} has linux/amd64 and linux/arm64"
done < <(printf '%s\n' "${images[@]}" | LC_ALL=C sort -u)
exit "${status}"
