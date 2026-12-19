#!/usr/bin/env bash
# Package target/release/service as the image $APP_IMAGE (default user-service-app:prod).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
ctx="$(mktemp -d)"
trap 'rm -rf "$ctx"' EXIT
cp target/release/service "$ctx/service"
docker build -f tests/qa/Dockerfile.package -t "${APP_IMAGE:-user-service-app:prod}" "$ctx"
