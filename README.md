[![SWUbanner](https://raw.githubusercontent.com/vshymanskyy/StandWithUkraine/main/banner2-direct.svg)](https://supportukrainenow.org/)

# User Service

[![Quality](https://github.com/VilnaCRM-Org/user-service/actions/workflows/quality.yml/badge.svg)](https://github.com/VilnaCRM-Org/user-service/actions/workflows/quality.yml)
[![Tests](https://github.com/VilnaCRM-Org/user-service/actions/workflows/tests.yml/badge.svg)](https://github.com/VilnaCRM-Org/user-service/actions/workflows/tests.yml)
[![Contracts](https://github.com/VilnaCRM-Org/user-service/actions/workflows/contracts.yml/badge.svg)](https://github.com/VilnaCRM-Org/user-service/actions/workflows/contracts.yml)
[![Security](https://github.com/VilnaCRM-Org/user-service/actions/workflows/security.yml/badge.svg)](https://github.com/VilnaCRM-Org/user-service/actions/workflows/security.yml)
[![codecov](https://codecov.io/gh/VilnaCRM-Org/user-service/graph/badge.svg)](https://codecov.io/gh/VilnaCRM-Org/user-service)
[![Latest release](https://img.shields.io/github/v/release/VilnaCRM-Org/user-service)](https://github.com/VilnaCRM-Org/user-service/releases/latest)
[![License](https://img.shields.io/github/license/VilnaCRM-Org/user-service)](LICENSE)

User Service is the VilnaCRM account service: registration and confirmation, sign-in with sessions and refresh tokens, two-factor authentication, passkeys, social sign-in, avatars, password reset, e-mail change and the OAuth 2 server. It is a pure Rust service that runs on the k3s stack.

## Baseline

- Rust 1.100.1, pinned in `rust-toolchain.toml`, in a workspace with domain, application and infrastructure crates per bounded context (`shared`, `health-check`, `user`, `oauth`)
- REST and GraphQL endpoints with generated OpenAPI and GraphQL contract snapshots under `.github/`
- PostgreSQL (CloudNativePG) behind PgBouncer, with migrations and compile-time checked queries
- A transactional outbox that publishes domain events to Kafka, an idempotent consumer, Valkey for cache and lockout counters, SMTP for mail, Cloudflare R2 for avatars through `object_store` and GO Feature Flag for feature flags
- Delivery as a Helm chart (`deploy/chart/`) with Argo Rollouts canaries; images are published to GHCR and signed with cosign
- An architecture gate (`make architecture`) that keeps domain crates free of frameworks, and a C4 model in `workspace.dsl`
- Unit, integration, end-to-end and load tests, and on-demand mutation tests
- A Make command surface that runs natively or in containers
- Workflows for quality, tests, contracts, change control, security and releases

## Supported host platforms

| Platform | Status |
| --- | --- |
| Linux x86_64 | Verified in CI |
| Linux aarch64 | Supported through `RUN_IN_CONTAINER=1`; not verified |
| macOS | Supported through `RUN_IN_CONTAINER=1`; not verified |
| Windows | Supported through WSL 2; not verified |

## Quick start

Check the host, then set up the repository:

```bash
make doctor
make bootstrap
```

When the stack is running, these addresses answer:

| URL | What it serves |
| --- | --- |
| <http://localhost:8081/api/docs> | OpenAPI documentation |
| <http://localhost:8081/api/graphql> | GraphQL endpoint |
| <http://localhost:8081/api/health> | Readiness report |
| <http://localhost:8081/ping> | Liveness probe |
| <http://localhost:8080> | Architecture model viewer |

[`docs/getting-started.md`](docs/getting-started.md) covers native mode, container mode, the development container, stopping and cleaning.

## AI workflow

The repository carries guidance for AI coding assistants in `AGENTS.md`, `CLAUDE.md` and `.claude/skills/`. The prompt pattern that works best is explicit and repository-aware:

> Read `AGENTS.md`, pick the matching skill, implement the change, and verify it with `make ci` (the fast local run; `make ci-full` adds the delivery stage that GitHub also runs).

The single list of verification targets is in the "Verification" section of [`AGENTS.md`](AGENTS.md). Other files link to it and do not repeat it.

## Everyday commands

`make help` prints every target. [`docs/make-targets.md`](docs/make-targets.md) describes each one, its class, what it needs and where its test is.

## CI model

Pull requests run the Quality, Tests, Contracts, Change control, Security, Repository and Load tests workflows, including the smoke load profile. Mutation testing is on demand (`make mutation-tests`, `make mutation-tests-diff`) and is no gate of `make ci`, `make ci-full` or of a pull request; a weekly schedule runs a rotating part of the mutation suite, a clean bootstrap, the security gates and the dev-container build. The average, stress and spike load profiles run on demand (`make load-tests`). A release is cut from `main` when conventional commits call for one. Every workflow calls the same Make targets that run locally, so a green `make ci-full` predicts a green pull request; `make ci` skips the delivery stage (production image, image scan, Schemathesis, smoke load tests, service checks). [`docs/repository-settings.md`](docs/repository-settings.md) lists the required status checks and repository settings.

## Adding a bounded context

New contexts follow [`docs/new-service.md`](docs/new-service.md): `make new-context group=<group> context=<context>` creates the three layer crates, and the same change updates `workspace.dsl` and the contract snapshots. Rate limiting is the job of the API gateway; the service keeps only the sign-in lockout and in-process fallbacks.

## Load testing

The k6 scenarios live in `tests/Load/`. `make load-tests` runs them locally. Profiles, budgets, the isolated environment and costs are in [`docs/load-testing.md`](docs/load-testing.md).

## Documentation

- [`docs/README.md`](docs/README.md) — index of all documents
- [`docs/getting-started.md`](docs/getting-started.md) — prerequisites and first request
- [`docs/architecture.md`](docs/architecture.md) — layers, crates, request flow and error model
- [`docs/adr/README.md`](docs/adr/README.md) — decision records
- [`docs/new-service.md`](docs/new-service.md) — adding a bounded context
- [`docs/environment.md`](docs/environment.md) — environment variables
- [`docs/make-targets.md`](docs/make-targets.md) — Make targets
- [`docs/operations.md`](docs/operations.md) — migrations, probes, logs and shutdown
- [`docs/troubleshooting.md`](docs/troubleshooting.md) — common failures
- [`docs/extension-seams.md`](docs/extension-seams.md) — where the service is extended
- [`docs/load-testing.md`](docs/load-testing.md) — load tests
- [`docs/repository-settings.md`](docs/repository-settings.md) — repository settings
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — how to contribute
- [`SECURITY.md`](SECURITY.md) — how to report a vulnerability

## License

This project is released under [CC0-1.0](LICENSE).
