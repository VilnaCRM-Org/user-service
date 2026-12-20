# Research: rewrite user-service in Rust for the Kubernetes platform (#621)

Bundle: `specs/621-rust-rewrite/`. Issue: VilnaCRM-Org/user-service#621, "feat: rewrite user-service in Rust for the Kubernetes platform". Sources: the issue body, the behavioural inventory of the PHP service, the mapping of all 57 open issues and pull requests, the Rust template and the two sibling Rust services, and the earlier PHP plan `specs/573-k8s-migration-e14-e33/`.

## 1. Current state

### 1.1 The PHP service on `main`

- PHP 8.3, Symfony 7.2, API Platform 4.1, MongoDB through Doctrine ODM, hexagonal layers with CQRS. 954 PHP files and about 52,400 lines under `src/`, in four contexts: `User`, `OAuth`, `Internal/HealthCheck` and `Shared`.
- Contract snapshots: `.github/openapi-spec/spec.yaml` (35 operations) and `.github/graphql-spec/spec` (5 queries plus the API Platform artefacts, 33 mutations).
- Acceptance suite (at planning time; the head holds 42 files, 879 scenarios and 5,069 steps): 36 Behat feature files under `features/` with 813 scenarios (the issue says 37 files; a count of the tree gives 36 files and 813 `Scenario`/`Scenario Outline` headers, so the scenario total matches).
- PHPUnit: about 3,770 unit tests (100 % line coverage gate), 229 integration tests, 77 memory tests; Infection mutation testing.
- k6 load scripts for 36 REST and 20 GraphQL scenarios under `tests/Load/`; Schemathesis through `scripts/schemathesis-validate.sh`.
- AWS-bound runtime: SQS (Symfony Messenger), SES through `MAILER_DSN`, S3 avatars, CloudWatch EMF metrics, LocalStack in compose. The AWS test and prod accounts were emptied on 2026-12-11, so there is no data to migrate.

### 1.2 Behaviour that must survive (from the inventory)

| Area | Behaviour a rewrite can get wrong |
| --- | --- |
| Request pipeline | Body limit 65,536 B (avatar upload: max(65,536, AVATAR_MAX_BYTES + 1 MiB)) → 413 problem; GraphQL batch (JSON list) → 400 `about:blank`; unknown method → 405 with `Allow`; malformed UUID under `/api/users/` → 404 `/errors/404`; unknown collection query parameter → 400 `/errors/400`. |
| Errors | `application/problem+json` with `type /errors/<status>` (or `about:blank` for auth failures), translated `title`/`detail`; the domain-exception-to-status table (17 rows); GraphQL `extensions.code` and `extensions.status`. |
| Headers | HSTS, nosniff, `X-Frame-Options: DENY`, Referrer-Policy, CSP `default-src 'none'; frame-ancestors 'none'`, Permissions-Policy, no `Server`; `Cache-Control: no-store` with ETag and Last-Modified stripped on every response except a successful avatar serve. |
| Rate limits | 29 token-bucket limiters keyed by IP, e-mail, user or client; REST and GraphQL share a budget; endpoint limiters are consumed before the global one; 429 problem with `Retry-After` only. |
| Auth | RS256 access JWT (900 s; `iss`, `aud`, `sid`, `roles`), `__Host-auth_token` cookie, bearer over cookie, refresh tokens hashed with rotation, a 60 s single grace reuse and theft detection, lockout 20 failures in 3,600 s → 900 s lock with 423 and `Retry-After: 900`. |
| 2FA | TOTP SHA1/6/30 s, current and previous window, replay guard; 8 recovery codes `XXXX-XXXX` hashed with Argon2id; pending 2FA session 300 s and 5 attempts. |
| Profile | E-mail change becomes pending until confirmed; step-up rules (sign-in within 300 s, 2FA code when enabled); `setPasswordUser` for social-only accounts. |
| Passkeys | WebAuthn ES256/RS256, attestation none, resident key and user verification required, 32 B challenges with one-time atomic claim, a production readiness gate (503). |
| OAuth | Authorization server with `client_credentials`, `authorization_code` with PKCE and `refresh_token`; the `password` grant already answers 400 `unsupported_grant_type` on `main` (#472 closed). Social sign-in with Google, GitHub, Facebook and Twitter. |
| Avatars | JPEG/PNG/WebP sniffed by content, limits before decode, EXIF orientation, centre crop, 512×512 WebP, server key `[a-f0-9]{32}.webp`, owner-only, replacement deletes the old object. |
| Mail | Three templates (`email_confirmation`, `password_reset`, the generic `confirm` notice with the real "Welcome1" typo), locale from `Accept-Language` (en, uk). |
| i18n | `translations/{messages,validators}+intl-icu.{en,uk}.yaml`, 212 lines in all, one ICU plural (`batch.too_large`). |

### 1.3 The Rust baseline

- `rust-service-template` derived in scratch with `new-service.sh` (description "User Service"): workspace resolver 3, edition 2024, toolchain 1.99.1, crates `crates/company-subdomain/some-module/*` (example), `crates/internal/health-check/*`, `crates/shared/*`, `crates/service`, `tests/support`, `tests/e2e`, `xtask`. It still carries `aws-config`, `aws-sdk-sqs`, an SQS health probe and LocalStack.
- Gates of the template: 100 % line and function coverage (llvm-cov over nextest), zero surviving mutants on the diff (cargo-mutants, sharded in CI), clippy pedantic plus a restriction list with complexity limits, `cargo xtask arch` layer allow-lists, cargo-deny (licences, bans, workspace-dependency duplicates and unused entries denied), cargo-shear, contract snapshots with oasdiff and a GraphQL diff, Spectral, Schemathesis, k6 smoke, Trivy, gitleaks, repository lints. `make ci` runs seven stages; the ten keys of the story-dispatch rule all map to targets of the same name.
- The template's protected files include `architecture.toml`, `deny.toml`, `rust-toolchain.toml`, `.cargo/*`, `.config/nextest.toml`, `make/gates.mk`, the repository lint ignore files and the `[workspace.lints]` table; changing them needs the `approved-config-change` label (pre-approved for this work).
- notification-service (toolchain 1.100.1) is the model for "no AWS", krafka (`=0.32.1`), Valkey through the `redis` crate, hand-rolled Prometheus metrics and the Helm chart under `deploy/helm/`. api-gateway-service is the model for sqlx, migrations as a Job, the outbox relay, idempotent consumption and `jsonwebtoken` 10.4.0 with RS256 PEM keys.

## 2. Surface the change touches

Everything: the PR replaces the PHP code base with a Rust workspace in the same repository. The contexts after the change are `identity/user`, `identity/oauth`, `internal/health-check` and the shared crates. Neither identity context exists in a Rust `[workspace].members` today (the repository has no Cargo workspace), so Epic 1 opens with the two scaffold stories.

| Surface | Kept as | Notes |
| --- | --- | --- |
| 35 REST operations | identical paths, methods, statuses, bodies, cookies and headers | the OpenAPI snapshot is regenerated from utoipa and diffed against `main` |
| GraphQL SDL | semantically identical schema including the API Platform artefacts (`node`, `Iterable`, `emptyResponse`, `healthCheck`, `authPayload`) | async-graphql 7.2.1 |
| 813 scenarios | run by the template's cucumber harness with Rust step definitions in the PHP step wording | feature text unchanged unless the PRD's change register lists a reason |
| Persistence | PostgreSQL 19 behind PgBouncer transaction mode; 15 document tables plus `confirmation_tokens`, `outbox_messages`, `processed_messages`, `mail_deliveries` | expand-only sqlx migrations |
| Ephemeral state | Valkey: lockout, rate limiters, social OAuth state, read cache | pending 2FA and passkey challenges stay in PostgreSQL with an expiry predicate and the reaper |
| Messaging | Kafka through a transactional outbox (`user.events.v1`, `notifications`), idempotent consumers, retry and DLQ topics | krafka |
| Mail | SMTP through lettre (rustls), durable intent in `mail_deliveries` | Mailpit locally |
| Avatars | S3-compatible object store (Cloudflare R2) through `object_store`; local filesystem driver for local and Schemathesis | no `aws-*` crate |
| Deploy | Helm chart, workers, PreSync migrate Job, reaper CronJob, Argo Rollouts canary and gate Jobs, NetworkPolicy, flags, Tilt fragment, gateway route file | installation in a cluster is out of scope |

## 3. Risks

| # | Risk | Mitigation in the plan |
| --- | --- | --- |
| R1 | The OAuth 2 authorization server has no maintained Rust library; it is the largest feature risk. | Epic 5 builds it in-house in four stories with RFC 6749 error tests and the 38 `oauth.feature` scenarios. |
| R2 | GraphQL SDL parity: async-graphql orders and describes types differently from API Platform. | Story 2.11 pins the artefact types; story 16.1 proves `graphql-diff` against `main` reports no breaking change. |
| R3 | OpenAPI parity: utoipa component names differ from API Platform's. | Component names are copied from the PHP snapshot; oasdiff compares resolved schemas; story 16.1. |
| R4 | Contract gates against `main` stay red while routes are missing. | `openapi-diff` and `graphql-diff` are reported, not blocking, until story 16.1, which makes them blocking (Constraints). |
| R5 | 813 scenarios can only pass once every endpoint exists. | An allow-list of enabled feature files grows story by story (story 1.7); story 16.5 removes it and runs all files. |
| R6 | Time-dependent scenarios (lockout windows, limiter refill, expiry) cannot travel time against a real Valkey. | The e2e world uses a fake clock with in-memory fakes of the Valkey-backed ports; integration tests prove the real adapters. |
| R7 | sqlx prepared statements under PgBouncer transaction mode. | Story 2.1 disabled the statement cache (re-enabled by the owner decision of 2026-12-20 behind PgBouncer 1.21 or later with `max_prepared_statements`, see the deviations), adds the pooler-safety check and runs the integration suite through a compose PgBouncer profile. |
| R8 | webauthn-rs is MPL-2.0 and absent from the deny.toml licence list. | One labelled protected change in story 1.3 with a crate-scoped exception and its reason. |
| R9 | lettre's default features pull native-tls (banned). | `default-features = false` with tokio1-rustls and aws-lc-rs. |
| R10 | Coverage and mutation cost on a code base several times larger than notification-service. | Small files with sibling `tests.rs`, one fake per port, mutation sharding sized in story 1.3. |
| R11 | Parallel implementers collide on shared files (`Cargo.toml`, `Cargo.lock`, `lib.rs` module lists, the composition root, migrations). | Story 1.5 pre-creates one route and schema slot per feature area; migrations carry story-derived version numbers; lock conflicts are resolved by regeneration (Constraints). |
| R12 | Gates scan the parked PHP tree during the build. | The PHP tree lives under `legacy/php/` and is excluded in the lint ignore files by story 1.3, then deleted with its ignore entries by story 16.6. |
| R13 | The image crate encodes WebP losslessly only; PHP used quality 85 lossy. | The contract fixes type, size and key format only; the size of a 512×512 lossless avatar is checked in story 12.1 against the 2 MiB serving budget. |

## 4. Open questions and decisions

> Assumption: The work happens in place in VilnaCRM-Org/user-service, in one pull request on branch `claude/optimistic-lamport-kogqc1`. The harness requires that name, which deviates from the plugin's `<type>/<N>-<slug>` branch grammar; the issue number 621 comes from the orchestrator's handle instead of the branch.

> Assumption: The derived template tree (scratch `derive/user-service`, flavour `app`, produced by `new-service.sh`) is imported by the orchestrator as the bootstrap commit before story 1.1, as `/rs-sdlc-new-service` makes its import commit before any story; the same commit moves the PHP tree to `legacy/php/` with `git mv` so implementers can read it and history is kept.

> Assumption: Toolchain 1.100.1, edition 2024, as notification-service; the bump from the template's 1.99.1 is part of the protected story 1.3.

> Assumption: Bounded contexts mirror PHP: group `identity` with contexts `user` and `oauth`; `internal/health-check`; `shared/{domain,application,infrastructure}`; the `service` binary with the subcommands `serve`, `migrate`, `outbox-relay`, `mail-relay`, `consume`, `reap`, `redrive`, `replay-outbox`, `healthcheck`, `openapi-export`, `graphql-export`, `check-config`, `seed-oauth-client` and `seed-schemathesis` (the last two compiled only with the test-fixtures feature). The template's `some-module` context and every AWS, SQS and LocalStack part are removed.

> Assumption: `identity/oauth` does not depend on `identity/user`; the OAuth application layer declares a resource-owner port that the composition root implements over the user application layer, so `[contexts]` stays `user = ["shared"]`, `oauth = ["shared"]`.

> Assumption: Pending 2FA sessions and passkey challenges are PostgreSQL rows with an expiry predicate on every read and the reaper (mapping OQ-2, UR-FR-06); confirmation tokens move from Redis to a PostgreSQL table `confirmation_tokens` so the mail intent is written in the same transaction (UR-FR-13).

> Assumption: Valkey runs as a Sentinel-capable primary (as api-gateway-service), reached over TLS with an ACL user, through the `redis` crate.

> Assumption: Password hashing stays bcrypt cost 12 (verifies `$2y$` and `$2b$`, re-hashes on sign-in when the cost differs), the user's decision; this supersedes the mapping's OQ-9 recommendation of Argon2id. Recovery codes stay Argon2id (memory 19,456 KiB, one thread).

> Assumption: All existing in-app rate limiters are kept for parity (29 limiters, `rate_limiting.feature` must pass); moving them to the gateway is a later, separate change, so UR-FR-24 is partly deferred.

> Assumption: The OAuth `password` grant is already rejected on `main`, and its two scenarios (`oauth.feature`, `auth_gate.feature`) already assert `unsupported_grant_type`, and neither snapshot mentions the grant. The rewrite therefore has no intended contract change; any snapshot difference against `main` is a defect unless the PRD's change register lists it.

> Assumption: Feature text stays unchanged. The scenarios that assert the absence of PHP artefacts ("MongoDB", "Symfony", ".php", "ObjectId") pass as written against a Rust service and are kept; comments that name Symfony or MongoDB are kept as history. The change register in the PRD starts empty.

> Assumption: The template's own feature files are handled as follows: the PHP `health_check.feature` replaces the template's; `api_docs.feature`, `graphql.feature` and `http_errors.feature` are rewritten against user-service routes; `example_api_resource.feature` is deleted with the example context. Liveness is `/healthz`; the template's `/ping` stays as an alias so template-sync files keep working.

> Assumption: The e2e world runs the router in process against a real PostgreSQL database per scenario and uses in-memory fakes, driven by one fake clock, for the Valkey-backed ports, the bus, the mailer, the object store, the social providers and the flag provider; integration tests prove each real adapter against the compose services.

> Assumption: Workers are `web` (`serve`), `worker-outbox` (`outbox-relay` and `mail-relay`) and `worker-events` (`consume`). The earlier plan's `worker-registrations` is dropped because batch registration is one synchronous transaction (UR-FR-02).

> Assumption: Metrics are hand-rolled Prometheus text exposition as in both sibling services (a `tracing` layer folding `metric` events into a registry with a label sanitiser), so no metrics crate is added and the label rules are shared with the siblings.

> Assumption: Localisation uses an in-house catalogue: the four YAML files are converted once to JSON resources with identical keys and texts, and a small ICU-subset formatter handles `{name}` arguments and the one plural (en: one/other; uk: one/few/many/other). Fluent would need the messages rewritten in another syntax, and `serde_yaml` is unmaintained (cargo-deny `unmaintained = all`).

> Assumption: `jsonwebtoken` is pinned to 10.4.0 with `aws_lc_rs` and `use_pem`, the same as api-gateway-service, so the gateway verifies the access tokens with the same library; `time` is the date-time crate because sqlx's `time` feature is used by api-gateway-service.

> Assumption: HTTP clients (social providers, OFREP) use `reqwest` with rustls on aws-lc-rs; `oauth2` 5.0 is the social client.

> Assumption: Avatars are encoded as lossless WebP by the `image` crate (no C dependency); EXIF is read with `kamadak-exif` and never written.

> Assumption: New service-specific gates (pooler safety, migration lint, no-legacy grep, flags lint, chart tests, promtool) are targets in `make/service.mk`, run by a service workflow; the Makefile's `CI_*_TARGETS` lists stay as the template ships them to keep template sync clean.

> Assumption: Mapping answers: OQ-1 `user.events.v1` carries ids and the event name only; OQ-3 all 15 tables kept 1:1; OQ-5 the service keeps CORS (deny-all default) until the gateway route owns it; OQ-6 99.5 % over 30 days is the proposed SLO and the owner signs it before the alert rules are enabled; OQ-7 no cascade on client removal; OQ-8 `object_store`; OQ-10 the mail-intent semantics are kept as one table and one relay loop, without the multi-key rotation procedure; OQ-11 everything ships in this PR; OQ-12 the audit line keeps the full source address and no e-mail; OQ-13 the deployed smoke reads no mail; OQ-14 the superseded PRs and obsolete issues are closed by a maintainer after merge, never by this PR; OQ-15 the trusted client address comes from `GATEWAY_CLIENT_ADDRESS_HEADER` (default `X-Forwarded-For`) only when the peer is inside `GATEWAY_PROXY_TRUSTED_CIDRS`.

> Assumption: The 2026-12-01 memory note to fix the open bug and security issues one by one in PHP is stale; those issues become Rust requirements here (mapping §0).

> Assumption: The issue body holds requirements only; it contains no instruction to skip a check, push or label, so nothing was ignored.
