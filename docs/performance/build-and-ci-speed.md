# Build and CI speed

Issue #621, pull request 622. Scope: the local edit, compile and test loop; the stages of `make ci`; and the wall time and runner-minutes of the pull-request workflows on GitHub. One gate left the pull-request pipeline by the owner's decision of 2026-12-20: mutation testing now runs on demand (`make mutation-tests`, `make mutation-tests-diff`) and in the scheduled run, not on every pull request (commit `60cd9612`, by another worker; its effect is the difference between the two baselines below). This work changed no coverage floor, lint level, scenario count or contract snapshot, and neither did the release profile of the shipped binary (fat LTO, one codegen unit, mimalloc). The same numbers, machine-readable, are in [`build-and-ci-speed.json`](build-and-ci-speed.json).

## Headline

- GitHub, pull-request pipeline, cached run against the baseline after mutation testing left it:
  - runner-minutes 222 to 137 (−38 %);
  - critical path 29.2 to 22.7 minutes (−22 %), of which about 13.5 minutes is execution and the rest is waiting for a free runner;
  - longest job 24.6 to 12.6 minutes;
  - production image builds per run 6 to 1.
  - With mutation testing (`2f502512`) the run was 51.6 minutes and 517 runner-minutes.
  - After the owner removed the Bats jobs as well (cached run `4c59426f`): runner-minutes 222 to 61 (−72 %), critical path 29.2 to 13.1 minutes (−55 %); the first warm run with a source change (`9e901c8d`) took 85 runner-minutes and 17.6 minutes.
- Local edit, compile and test loop:
  - cold test build 3:45 to 2:29 (−34 %);
  - rebuild after a domain-crate edit 14.2 to 9.7 s (−32 %);
  - `target/` 8.5 to 4.1 GB;
  - peak build memory 2.6 to 1.9 GB.
- Local `make ci`:
  - `tests-with-coverage` 364 to 300 s;
  - `e2e-tests` run phase 467 to 418 s;
  - `complexity` 20 to 0.4 s once the pending `gates.mk` change is approved.

## Method

- Local: a 4 vCPU, 15 GiB container, Rust 1.100.1, Docker 29.9.3 and the compose backing services. Wall time, peak RSS and CPU come from `/usr/bin/time -v`. Incremental rebuilds come from `hyperfine` (three runs after one warm-up), each after a `touch` of the named file. Measurements run back to back on an idle host unless noted.
- GitHub: job durations, runner-minutes (the sum of all job durations) and the critical path (first job created to last job finished) come from the REST API for every workflow run of one commit.
  - Baseline: `0384f38b`, the first complete run after mutation testing left the pipeline. The earlier `2f502512`, with mutation testing, took 51.6 minutes and 517 runner-minutes.
- Gates that download packages inside a container fail in this environment because the proxy CA is not trusted there. These are `lint-yaml`, `lint-prettier`, `lint-load-tests`, `validate-architecture-model`, `validate-openapi-spec`, `openapi-diff` and `graphql-diff`. Their failures are environmental and are not timed here. The complete runs under "Fast local `make ci`" are the exception: they passed `NODE_IMAGE` and `PYTHON_IMAGE` as local images that trust the proxy CA, so these gates ran and passed.

## Local development loop

The command is `cargo nextest run --locked --workspace --lib --bins --features service/test-fixtures --no-run`: the build-only variant of `UNIT_CMD` (the first command of `make unit-tests`), which compiles the same test binaries and runs none of them. The unit-test run row is the full `UNIT_CMD`.

| Metric | Before (full debuginfo) | After | Change |
| --- | --- | --- | --- |
| Cold build | 3:45 | 2:29 | −34 % |
| Rebuild after an edit of `shared-domain` | 14.2 s | 9.7 s | −32 % |
| Rebuild after an edit of `user-domain` | 12.5 s | 8.4 s | −33 % |
| Rebuild after an edit of `user-application` | 9.6 s | 6.6 s | −31 % |
| Rebuild after an edit of the `service` binary | 1.55 s | 1.24 s | −20 % |
| Unit-test run | 30.2 s | 27.8 s | −8 % |
| Peak RSS of the build | 2.6 GB | 1.9 GB | −27 % |
| Size of `target/` | 8.5 GB | 4.1 GB | −52 % |

The change is in `Cargo.toml`: `[profile.dev] debug = "line-tables-only"` and `[profile.dev.package."*"] debug = false`. The workspace crates keep line tables, so backtraces and panics still name file and line, and the dependencies carry no debuginfo. A debugger session that needs variables sets `CARGO_PROFILE_DEV_DEBUG=full` for that build. The variants measured on the way:

| Variant | Cold build | `shared-domain` rebuild | `target/` |
| --- | --- | --- | --- |
| Full debuginfo (before) | 3:45 | 14.2 s | 8.5 GB |
| Line tables everywhere | 3:01 | 10.9 s | 5.0 GB |
| Line tables everywhere, linked with mold | 2:52 | 11.7 s | 5.1 GB |
| No debuginfo at all | 2:30 | 9.3 s | n/a |
| **Shipped: line tables for the workspace, none for dependencies** | **2:29** | **9.7 s** | **4.1 GB** |

## Local `make ci`, per stage

These are cold `target/` timings in seconds, for the baseline tree, with one row per gate that changed.

| Stage or gate | Before | After | Note |
| --- | --- | --- | --- |
| ci-preflight (the gates that ran) | 107 | unchanged | dominated by `secrets-scan` (73 s) |
| ci-static-analysis | 436 | about 416 with the complexity change | `check-crate-isolation` 181, `static-analysis` 110, `check-requirements` 118 |
| `complexity` after `lint-code` | 19.5 to 20.2 | 0.4 (cached replay) | applied after owner approval: `COMPLEXITY_CMD = $(LINT_PROD_CMD)` |
| `tests-with-coverage` | 364 | 300 | −18 %, profile change (smaller objects and links) |
| `e2e-tests` (same tree, back to back) | 552 | 431 | run phase 467 to 418 s, −10 %, template database; 877 of 877 scenarios before and after |
| `doc-tests` | 87 | unchanged | a separate feature set (see "Rejected") |
| `build-prod-image`, cold | 560 | unchanged | release profile untouched |
| `build-prod-image`, after a source change | 300 | unchanged | cargo-chef already caches the dependency layer locally |
| `build-prod-image`, nothing changed | 1 | unchanged | |
| ci-delivery in GitHub, per run | 6 image builds | 1 prod build and 1 fixtures build | see below |

## Fast local `make ci`

`make ci` is the fast local run and `make ci-full` keeps every gate that GitHub runs (see the amendment of [ADR 0009](../adr/0009-make-execution-model.md)). The main saving is the delivery stage, which only `make ci-full` runs: 1492 s in an earlier run on another 4 vCPU machine, reported by the owner without a breakdown. It is not timed here, because the image build, Trivy, k6 and kubeconform cannot reach their registries through the proxy of this container.

The table compares the rest. Each figure is the wall time of one complete run on the same machine (4 vCPU, 15 GiB) on 2026-12-22, in seconds, with 6404 tests and 918 end-to-end scenarios. Cold means an empty `target/` with the tool images and the cargo registry present; warm is an immediate rerun.

| Run | Before | After | Change |
| --- | --- | --- | --- |
| Cold | 1737 | 1456 | −16 % |
| Warm | not finished | 925 | not proven |

- **Before** is `make ci` of `main` (`da5cdfd3`) with its first four stages, one after the other. **After** is `make ci` of this change (`e2ec8c09`) with `CI_JOBS=2`. The later commits change only the interrupt handling and the output of `scripts/run-ci-stages.sh`, the tests and this document.
- **One run each.** Small differences between runs are not separated from noise.
- **Warm.** The run of `main` was cut off after 840 s, with 647 of 918 end-to-end scenarios started. At that rate it would have taken about 1000 s, which is an extrapolation. The end-to-end scenarios and the coverage run dominate a warm run, and this change does not make them faster.

Single gates, timed on an older tree (`aa0857a5` and this change on top of it) and on another machine, in seconds:

| Gate | Before | After | Why |
| --- | --- | --- | --- |
| `secrets-scan` | 96 | 14 | commits since `base_ref` and the working files instead of the full history |
| `complexity` | 11 | 0.5 | `lint-code` runs the production lint last, so the gate replays its cached result |
| `e2e-tests`, cold | 498 | 436 | it reuses the dependencies that the doc tests compiled |

- **Parallel stages.** On that tree, running the stages in parallel gained almost nothing over running them one after the other: they compete for the CPU and for the lock of `target/`, and the tests stage is most of the time. A failing stage does not stop the others, so a run takes as long as its slowest stage.
- **Local image build.** Thin LTO with 16 codegen units against the production profile (fat LTO, one unit): 592 to 389 s cold and 325 to 179 s after a source change. It applies to a local `make build-prod-image` and `make image-scan`. `CI`, `make ci-full` and `IMAGE_PROFILE=release` keep the production profile, which is also the default of the Dockerfile: the load-test stack builds with it, so a thin image in `make ci-full` would only be built twice.

## GitHub CI

| Job | Baseline `0384f38b` | After, run 1 `99fcb614` (no PR cache yet) | After, run 2 `39e4fa16` (cached) |
| --- | --- | --- | --- |
| Bats: load | 24.6 | 11.9 (part 1/2) and 6.7 (part 2/2) | 10.7 and 5.2 |
| Bats: contracts | 20.0 | 4.4 | 3.6 |
| Bats: tests 2/3 | 19.8 | 14.1 (2/4) and 11.1 (3/4) | 7.8 and 8.0 |
| Smoke load tests | 18.0 | 11.9 | 12.6 |
| Bats: tests 1/3 | 13.8 | 10.4 (1/4) | 10.3 |
| End-to-end tests | 13.2 | 8.6 | 9.5 |
| Schemathesis | 11.1 | 1.5 | 1.4 |
| Production-image scan | 10.2 | 0.4 | 0.5 |
| Tests and coverage | 8.6 | 7.5 | 6.1 |
| Production image build | (6 builds of 2 to 9 min inside other jobs) | 9.4 | 0.7 |
| Fixtures image build | (built inside Schemathesis and Bats: contracts) | 13.4 | 0.3 |
| **Critical path** | **29.2 min** | **28.4 min** | **22.7 min (−22 %); 13.5 min of it is execution, the rest is waiting for a free runner** |
| **Runner-minutes** | **222.2** | **198.9** | **137.1 (−38 %)** |

Run 1 had no pull-request cache: every Rust job and both image builds started cold, as every PR run did before, because caches were only saved on `main`. Its critical path is the cold fixtures image build followed by the slowest Bats shard, since every shard waits for both image builds (see "Pending approval"). Run 2 restored the caches that run 1 saved: both images came from the layer cache in under a minute, and the Rust jobs compiled only the workspace crates. In run 2 the jobs of the Tests workflow waited 53 runner-minutes in all for a free runner, at most 5.5 minutes at a time, because of the concurrency limit of the account and the pushes of other workers. The execution-only critical path is `changes` (0.2) + `build-image` (0.7) + `smoke-load-tests` (12.6), about 13.5 minutes. The longest job went from 24.6 to 12.6 minutes (−49 %).

### After the Bats removal

By the owner's decision of 2026-12-20, the Bats suite left the pull-request pipeline and `make ci` (commit `81ae2439`, made by the orchestrating session). `make bats` stays an on-demand target. The FR-30 negative cases of the flag linter moved into `make flags-lint`, so `service-checks` still runs them on every pull request.

| Metric | Baseline `0384f38b` | `81ae2439` (removal commit) | Run 1 `9e901c8d` (warm caches, source change) | Run 2 `4c59426f` (cached, docs only) |
| --- | --- | --- | --- | --- |
| Critical path | 29.2 min | 19.1 min (−35 %) | 17.6 min (−40 %) | 13.1 min (−55 %) |
| Runner-minutes | 222.2 | 80.0 (−64 %) | 84.9 (−62 %) | 61.4 (−72 %) |
| Longest job | 24.6 (Bats: load) | 11.9 (Smoke load tests) | 12.0 (CodeQL, not on the path) | 11.8 (Smoke load tests) |
| Jobs per run | 50 | 43 | 43 | 43 |

In the run of the removal commit `81ae2439` the image caches came from the earlier pull-request runs, and the source change of the security work rebuilt the application layer: prod image 6.5 min, fixtures image 10.1 min. Its critical path is `build-image` followed by `smoke-load-tests` (6.5 + 11.9 min) plus runner queueing.

Run 1 (`9e901c8d`, the head with the Bats removal and the review fixes) restored the caches, but its source change rebuilt the application layer of both images (prod 5.4 min, fixtures 11.1 min); its critical path is `build-image` and `smoke-load-tests` (5.4 + 11.6 min). Run 2 (`4c59426f`, a documentation-only push) is the cached steady state: both images come from the layer cache (0.3 and 0.6 min), and the critical path is `smoke-load-tests` (11.8 min) plus scheduling.

## What changed, and what each change gained

| Commit | Change | Measured gain |
| --- | --- | --- |
| `perf(#621): save build caches on pull requests and drop debuginfo in CI` | `cache-save-if` and the buildx `cache-to` also save on `pull_request`; PR caches are scoped to the PR ref, so `main` cannot be poisoned. The CI env has `CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_PROFILE_TEST_DEBUG=0`. | Before, every PR job logged "No cache found" and compiled about 970 crates. Run 2 shows the cached state. |
| `ci(#621): build the production image once per Tests run and share it` | `build-image` and `build-fixtures-image` build each image once, with the gha layer cache, and pass it as an artifact. `image-scan`, `schemathesis` and `smoke-load-tests` moved into `tests.yml` with their check names unchanged, and load the images. | 6 prod builds become 1. Image scan 10.2 to 0.4 min; Schemathesis 11.1 to 1.5; Bats: contracts 20.0 to 4.4; smoke 18.0 to 11.9. |
| `fix(#621): seed Schemathesis from the loaded fixtures image without --no-build` | `docker compose run` has no `--no-build`; the seed step uses the loaded image without `--build`. | Bats G21 passes locally in 62 s with no build. |
| `ci(#621): shard the slow Bats jobs` | tests is split into 4 slices by name, and every test name matches exactly one slice. load is split into 2 parts by file, so a new test cannot be dropped. | Longest Bats job 24.6 to 14.1 min. |
| `ci(#621): skip the Bats jobs for a change of Rust sources and documentation only` | A classifier script that failed open (`!= 'false'`) and was read from the base commit. | Superseded the same day: the owner removed the Bats jobs from PR CI (`81ae2439`), and the classifier went with them. |
| `perf(#621): keep line tables only in development and test builds` | Cargo dev and test profile. | Local loop table above. Coverage 364 to 300 s. |
| `perf(#621): compile through sccache when it is installed` | The Makefile exports `RUSTC_WRAPPER=sccache` when sccache is on the PATH. `SCCACHE=0` switches it off, and a caller's value wins. | Not measured: the sccache download was refused in this container. It does nothing on a machine without sccache, including the hosted runners. |
| `perf(#621): copy each end-to-end scenario database from one migrated template` | One migrated template database per run; each scenario gets `CREATE DATABASE … TEMPLATE`. | e2e run 467 to 418 s locally. |

## Tried and rejected

- **mold linker** (approved, not applied). Rust 1.100 already links with `rust-lld` on x86_64 Linux. With mold, the `shared-domain` rebuild took 11.7 s against 10.9 s, and the cold build 2:52 against 3:01, which is noise. mold would add a system dependency (CI runners, the dev image, macOS) for no gain, so `.cargo/config.toml` is unchanged.
- **rustdoc with `--all-features`**, so that it shares dependency artifacts with clippy: 14.8 s became 16.7 s. There was no reuse.
- **Higher e2e concurrency** (8 to 24) and **PostgreSQL with fsync, synchronous commit and full-page writes off**: 417 s and 417 s, both unchanged. The remaining e2e time is spent inside the scenarios, not in the runner or the database.
- **Skipping `check-crate-isolation` unless a manifest changed**: a source change alone can break an isolated build, through feature unification, so skipping it would weaken the gate. It stays on every run (181 s locally, 3 to 4 min in CI, never on the critical path).
- **cargo-hakari (a workspace-hack crate)**: it would add a crate to the layer model (`architecture.toml`, `workspace.dsl`, crate isolation, cargo-shear). The feature-unification rebuilds it would remove run on separate runners in CI. Not built.
- **BuildKit cache mounts for the cargo registry and target**: they are not exported to the gha cache, so they help only a local builder. The cargo-chef layers already cache the dependencies: locally, a cold build takes 9:20 and a source-only change 5:00.

## Owner decisions

- `make/gates.mk`: `COMPLEXITY_CMD = $(LINT_PROD_CMD)`, approved and applied. The complexity lints are warn-level lints that `-D warnings` already denies, so the gate becomes a cached replay after `lint-code` (about 20 s to 0.4 s locally). The gate tightens, because it now fails on any warning.
- A weekly scheduled `make bats`: declined by the owner on 2026-12-20. Replaced on 2026-12-26: the Bats and mutation suites run every night on `main`.

## Failures seen that this work did not cause

- `Bats: surface`: 4 tests (the doctor and `make ci CI_STAGES=help`) failed in the baseline run and in run 1, because the doctor required cargo-mutants after mutation testing left `make ci`. Fixed in `d1b415a3`: the doctor reports cargo-mutants as optional.
- `Repository lint`: typos flagged the spelling of a test name in `crates/service/src/http/client_address/tests.rs`; it belongs to the security work.
- `Repository invariants` at `9e901c8d`: rule (d) reports that `scheduled.yml` runs `make check-database-isolation`, `image-runtime-test`, `integration-tests-pooler` and `restart-load-test`, none of which is a gate of `make ci-list` or a CI-only target. These jobs were added by another session.
