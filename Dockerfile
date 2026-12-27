# syntax=docker/dockerfile:1.27@sha256:4edf897a3ffa55b89f906fc8cc78afdb3f1834cc9c7083565e611a8a7d5fe99e
# Stages: base -> chef -> planner -> cook -> builder -> prod   (production image)
#         cook -> fixtures-build -> fixtures                          (seed image of the Schemathesis run, never shipped)
#         base -> dev                                                 (development image)
# The tag of this image is the toolchain version: it equals rust-toolchain.toml and rust-version (G31 rule (c)).
# The compiler always runs on the platform of the builder, also for an image of another platform (stage cook): emulated, the
# arm64 build does not end within the 60 minutes of the publish workflow (docs/platform.md).
FROM --platform=$BUILDPLATFORM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS base
WORKDIR /app
ENV CARGO_TERM_COLOR=always \
    CARGO_NET_RETRY=10 \
    CARGO_INCREMENTAL=0 \
    SQLX_OFFLINE=true

FROM base AS chef
ARG CARGO_CHEF_VERSION=0.1.78
RUN cargo install cargo-chef --locked --version "${CARGO_CHEF_VERSION}" \
 && rm -rf "${CARGO_HOME}/registry"

# The recipe holds manifests and the lock file only: it changes only when dependencies change.
FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS cook
# The Rust target of the image. For another platform than that of the builder it also installs the C cross compiler.
# `build.target` in the configuration of cargo holds for every cargo call below, so all of them write to target/<triple>/.
ARG BUILDARCH
ARG TARGETARCH
# hadolint ignore=DL3008 # build stage only: the cross compiler follows the Debian suite of the base image, and an exact version would break the build when the mirror drops it
RUN case "${TARGETARCH}" in amd64) arch=x86_64 ;; arm64) arch=aarch64 ;; *) echo "unsupported platform: ${TARGETARCH}" >&2; exit 1 ;; esac \
 && target="${arch}-unknown-linux-gnu" \
 && echo "${target}" > /rust-target \
 && printf '[build]\ntarget = "%s"\n' "${target}" > "${CARGO_HOME}/config.toml" \
 && if [ "${TARGETARCH}" != "${BUILDARCH}" ]; then \
      apt-get update \
      && apt-get install -y --no-install-recommends "crossbuild-essential-${TARGETARCH}" \
      && rm -rf /var/lib/apt/lists/* \
      && rustup target add "${target}" \
      && printf '[target.%s]\nlinker = "%s-linux-gnu-gcc"\n' "${target}" "${arch}" >> "${CARGO_HOME}/config.toml"; \
    fi
COPY --from=planner /app/recipe.json recipe.json
# Dependency layer: rebuilt only when a manifest or Cargo.lock changes. The production and the fixtures build both
# start here, so they run side by side in CI and share this layer.
# The release profile of Cargo.toml (fat LTO, one codegen unit) is the default; a local `make build-prod-image` passes
# thin LTO and 16 codegen units for a faster build. The values are exported once here, so the dependency layer, the
# production build and the fixtures build below agree and never recompile the dependencies against each other.
ARG RELEASE_LTO=fat
ARG RELEASE_CODEGEN_UNITS=1
ENV CARGO_PROFILE_RELEASE_LTO=${RELEASE_LTO} \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${RELEASE_CODEGEN_UNITS}
# cargo-chef does not read `build.target`: without the option it leaves its dummy libraries in target/<triple>/.
RUN cargo chef cook --release --locked --package service --recipe-path recipe.json --target "$(cat /rust-target)"

FROM cook AS builder
# Application layer. `.sqlx/` and `migrations/` arrive with this COPY.
COPY . .
RUN cargo build --release --locked --package service --bin service \
 && install -D target/*/release/service /out/service

FROM base AS dev
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
# hadolint ignore=DL3008 # dev stage only, never shipped: tools follow the security updates of the Debian suite, and exact versions would break the build when the mirror drops them
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl git jq make xz-utils \
 && rm -rf /var/lib/apt/lists/*
RUN rustup component add clippy rustfmt llvm-tools-preview
COPY make/tool-versions.mk /tmp/tooling/make/tool-versions.mk
COPY scripts/install-tools.sh scripts/install-bats.sh /tmp/tooling/scripts/
RUN --mount=type=secret,id=github_token,env=GITHUB_TOKEN \
    /tmp/tooling/scripts/install-tools.sh --with-watchexec \
 && /tmp/tooling/scripts/install-bats.sh --prefix /opt/bats \
 && rm -rf /tmp/tooling "${CARGO_HOME}/registry"
# Any uid may use the image: cargo state, the home directory and the build directory are world-writable
# mount points outside /app, so nothing is created in a bind-mounted checkout. The home directory has no sticky
# bit: the common-utils feature of .devcontainer/ appends as root to the .bashrc it gave the user there, which
# fs.protected_regular (set on hosted runners) refuses in a sticky world-writable directory owned by root.
RUN mkdir -p /cargo /home/dev /cargo-target \
 && chmod 1777 /cargo /cargo-target \
 && chmod 0777 /home/dev
ENV CARGO_INCREMENTAL=1 \
    CARGO_HOME=/cargo \
    CARGO_TARGET_DIR=/cargo-target \
    HOME=/home/dev \
    BATS_LIB_PATH=/opt/bats/lib \
    PATH=/opt/bats/core/bin:/usr/local/cargo/bin:${PATH}
EXPOSE 8081
CMD ["watchexec", "--restart", "--stop-signal", "SIGTERM", "--watch", "crates", "--watch", "migrations", "--watch", "Cargo.toml", "--watch", "Cargo.lock", "--", "cargo", "run", "--locked", "-p", "service", "--", "serve"]

# The fixtures image of the Schemathesis run: the same binary built with the `test-fixtures` feature, which adds the
# `seed-*` commands that the production binary does not contain (FR-36). It only seeds the database of the isolated
# load-test project (`make schemathesis-validate`); it is never published and the service under test is the prod image.
FROM cook AS fixtures-build
COPY . .
RUN cargo build --release --locked --package service --bin service --features test-fixtures \
 && install -D target/*/release/service /out/service

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS fixtures
COPY --from=fixtures-build --chown=0:0 --chmod=0555 /out/service /app/service
USER 10001:10001
ENTRYPOINT ["/app/service"]

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS prod
# One image runs every role: `serve` (the web role) and the workers `outbox-relay`, `mail-relay`, `consume` and `reap`
# are subcommands of the one binary, chosen by the command of the container. `make image-runtime-test` proves what follows.
LABEL org.opencontainers.image.licenses="CC0-1.0"
# Root owns the binary and nobody may write it. The base image holds no shell, package manager, git, setuid binary or
# file capability, and the build context holds no .env file or key (.dockerignore).
COPY --from=builder --chown=0:0 --chmod=0555 /out/service /app/service
ENV APP_ENV=prod \
    APP_HOST=0.0.0.0 \
    APP_PORT=8080 \
    APP_MANAGEMENT_PORT=9090
# glibc grows its mmap threshold after the first free of a 19 MiB Argon2id block and then keeps such blocks in the
# arenas of the blocking threads; a fixed threshold and two arenas keep the resident size flat (measured: 105 MiB
# growing to 125 MiB without, 8 MiB flat with).
ENV MALLOC_ARENA_MAX=2 \
    MALLOC_MMAP_THRESHOLD_=1048576
# The commit that `/version.json` answers; publish.yml sets it. Late in the stage, so that it invalidates no other layer.
ARG COMMIT_SHA=
ENV COMMIT_SHA=${COMMIT_SHA}
# A numeric uid with no passwd entry: Kubernetes `runAsNonRoot` accepts it, and it matches `runAsUser` of the chart.
# The root file system is meant to be read-only: a worker keeps its heartbeat file in /tmp, which the platform mounts
# as an in-memory volume.
USER 10001:10001
# 8080 serves the API, 9090 serves /metrics and the other management endpoints.
EXPOSE 8080 9090
STOPSIGNAL SIGTERM
# distroless has no shell, curl or wget: the binary probes itself (exec form is mandatory). This is the check of the
# web role; a worker overrides it with `["/app/service", "healthcheck", "--worker"]`, which reads its heartbeat file.
HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=3 CMD ["/app/service", "healthcheck"]
ENTRYPOINT ["/app/service"]
CMD ["serve"]
