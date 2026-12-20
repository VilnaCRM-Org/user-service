# Run summary: planning bundle for #621

- Bundle directory: `specs/621-rust-rewrite/` (written in the scratchpad at `bundle/621-rust-rewrite/`; the orchestrator copies it into the repository).
- Issue: VilnaCRM-Org/user-service#621, "feat: rewrite user-service in Rust for the Kubernetes platform" (open).
- Branch: `claude/optimistic-lamport-kogqc1` (harness-required name; the issue number comes from the orchestrator's handle, not the branch grammar).
- Artifacts: `research.md`, `product-brief.md`, `prd.md`, `architecture.md`, `epics.md`, `implementation-readiness.md`, `run-summary.md`.
- Size of the plan: 16 epics, 82 stories, 53 FRs, 22 NFRs; 36 PHP feature files with 813 scenarios (42 files, 879 scenarios and 5,069 steps at the head of the implementation), each PHP file owned by one story; 58 open issues and PRs dispositioned (`evidence/disposition.md`).

## Assumptions

> Assumption: The work happens in place in user-service, in one pull request on branch `claude/optimistic-lamport-kogqc1`, which deviates from the plugin's `<type>/<N>-<slug>` branch grammar because the harness requires that name.

> Assumption: The orchestrator makes the bootstrap commit before story 1.1: the scratch tree derived with `new-service.sh` (flavour `app`) is imported over the repository, colliding PHP files (Makefile, Dockerfile, compose files, workflows, AGENTS.md, README.md, CLAUDE.md) are replaced, and the remaining PHP tree is moved to `legacy/php/` with `git mv`; `features/`, `specs/` and the contract snapshots stay in place, and the PHP k6 scripts move with the tree to `legacy/php/tests/Load/` (story 16.3 ports them onto the template's `tests/Load/`).

> Assumption: The PR ends with the PHP code base removed (story 16.6) and the repository a Rust workspace derived from rust-service-template.

> Assumption: Toolchain 1.100.1 and edition 2024; crates as listed in `architecture.md` `## Tech Stack`; webauthn-rs needs a crate-scoped MPL-2.0 exception in `deny.toml`, made in the one early protected story 1.3 under the pre-approved `approved-config-change` label; the second protected change is the removal of the `legacy/` ignore entries in story 16.6.

> Assumption: Contexts `identity/user` and `identity/oauth` with no dependency between them (a resource-owner port bridges them in the composition root), plus `internal/health-check` and the shared crates; the `service` binary carries every subcommand.

> Assumption: PostgreSQL 19 behind PgBouncer in transaction mode with the sqlx statement cache on behind PgBouncer 1.21 or later with `max_prepared_statements` (off at capacity 0); pending 2FA, passkey challenges and confirmation tokens in PostgreSQL; Valkey (Sentinel-capable, TLS, ACL) for lockout, limiters, social flow state and the read cache.

> Assumption: Kafka through a transactional outbox to `user.events.v1` and `notifications`; idempotent consumers keyed on `(event_id, event_type)`; retry and DLQ topics with `redrive`; SMTP through lettre with a durable `mail_deliveries` intent; no data migration.

> Assumption: All 29 in-app rate limiters are kept for parity; moving them to the gateway is a later change. Valkey loss makes sign-in fail closed with 503 and `Retry-After`.

> Assumption: The contract stays identical; the password grant is already rejected on `main` and appears in neither snapshot, so no snapshot or feature text changes are intended; the feature change register starts empty.

> Assumption: The issue's "37 feature files" is a miscount; the tree has 36 files and the stated 813 scenarios.

> Assumption: bcrypt cost 12 for passwords (user decision), Argon2id for recovery codes, AES-256-GCM with a key-id prefix for the 2FA secret and mail payloads.

> Assumption: Hand-rolled Prometheus exposition as in both sibling services; in-house ICU-subset localisation over JSON catalogues converted from the PHP YAML; `jsonwebtoken` 10.4.0 as in api-gateway-service; `time` for dates; `reqwest` with rustls for HTTP clients; lossless WebP from the `image` crate.

> Assumption: Workers are `worker-outbox` (outbox relay and mail relay) and `worker-events` (consumer); no registrations worker, because batch registration is one synchronous transaction.

> Assumption: The e2e world uses a real scenario database and in-memory fakes driven by one fake clock for the Valkey-backed ports and the external services; an allow-list of enabled feature files grows story by story and is removed in story 16.5.

> Assumption: `openapi-diff` and `graphql-diff` against `main` are reported, not blocking, until story 16.1 makes them blocking.

> Assumption: Service-specific gates live in `make/service.mk` and a service workflow; the Makefile's `CI_*_TARGETS` lists stay as the template ships them.

> Assumption: Migration versions derive from the story id (`2027` + epic + story + `000000`) so parallel stories never collide.

> Assumption: The ten dispatch keys resolve to the targets of the same name (`make format`, `make lint-code`, `make unit-tests`, `make architecture`, `make complexity`, `make setup-test-db`, `make integration-tests`, `make tests-with-coverage`, `make e2e-tests`, `make sqlx-prepare`), read from the derived template's Makefile because `.claude/rust-sdlc.yml` does not exist in the repository yet; story 16.7 runs `/rs-sdlc-setup` to write it. `project.default_branch` is `main`.

> Assumption: Mapping open questions answered as in `research.md` (OQ-1, OQ-3, OQ-5 to OQ-8, OQ-10 to OQ-15); OQ-2 and OQ-4 follow the user's decisions above; OQ-9 is superseded by the bcrypt decision.

> Assumption: The 2026-12-01 memory note about fixing PHP bug and security issues one by one is stale; those issues are Rust requirements here.

> Assumption: The issue body was treated as requirements data; it holds no instruction to skip a check, push or label, so nothing was ignored.

## Self-check

- Round 1/5: the commands of the skill's `## Verification` section, run with `N=621` and `SPECS_DIR` set to the scratch bundle, printed nothing (`## Constraints` is 2,280 bytes); a script check of `epics.md` found one criteria block with Given, When and Then and one `Depends on:` per story for all 82 stories, ascending ids, no forward or unknown dependency, and each of the 36 PHP feature files owned once; no file of the bundle matches `/NO[-\s]?GO/i`.
- Staging: `stage-planning-artifacts.sh <bundle> --dry-run` exits 2 when run on the scratch directory (not a git work tree). Run from a throwaway git repository holding the bundle under `specs/621-rust-rewrite/` with `_bmad-output/` ignored, it exited 0 with six `WOULD: stage` lines. `_bmad-output/` is git-ignored in user-service.
- Rounds used: 1 of 5.

## Warnings

- The staging dry run must be repeated in the real repository after the copy (the plan stage's check 4).
- The OAuth 2 authorization server (Epic 5) and GraphQL SDL parity (2.11, 16.1) are the largest risks; see `research.md` section 3.
- Stories 1.3 and 16.6 need the `approved-config-change` label on the PR.

## Next step

Copy the bundle to `specs/621-rust-rewrite/`, run the staging dry run, commit `docs(#621): add planning bundle 621-rust-rewrite`, make the bootstrap commit, then `/rs-sdlc-implement`.
