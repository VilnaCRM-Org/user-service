# 0009. Make execution model

Planning decisions: DD-01 (Make execution model), DD-02 (content and order of the full check).

## Context

The PHP template runs most targets inside a container and decided that with a variable set only in CI, so a local run and a CI run could differ. Developers on a machine without a Rust toolchain still need a supported path, and the full check must be exactly as strict locally as in CI.

## Decision

Every target runs its tools natively in the current environment by default. The opt-in variable `RUN_IN_CONTAINER` runs tool targets in the development container instead. The opt-in is ignored when `CI` is non-empty or when the shell is already inside the development container. Targets that drive Docker themselves always run where Make runs. Test targets wrap their command in a small script that exports the variables of the committed environment files in order, so the same line yields a database host that fits the place it runs in. The Makefile includes no environment file.

`make ci` runs the environment check and then five ordered stages: cheap repository checks, static analysis, tests with coverage, contract checks, and delivery checks that need images. The Bats suite is not a stage since the owner decision of 2026-12-20; `make bats` runs it on demand. It stops at the first failure and prints `CI checks successfully passed!`. It sets build warnings to deny for its own run, so a local run is as strict as hosted CI. Every gate is check-style and changes no tracked file; fix-style targets are separate and are never called by the full check, a hook or a workflow. Backing services are started through prerequisites with `--no-recreate`, so a running service is never altered.

## Consequences

Container mode needs no toolchain on the host, which is the supported path on Linux aarch64 and macOS. `make ci` needs Docker, network access and a fetched `origin/main`. The suites run once under instrumentation and the Bats suite, run on demand, holds the negative test of every gate rather than a second passing run. Trade-off: since the owner moved the suite out of `make ci` and pull-request CI on 2026-12-20 to cut the CI time (the Bats jobs were the longest of a pull-request run), a change that breaks a gate's negative behaviour or a Makefile contract passes CI unnoticed until someone runs `make bats`; run it after any change to the Makefile, `make/`, `scripts/` or the workflows. Parallel stages were rejected because their output interleaves and they share build locks. The list of gates is shown once, in the verification section of `AGENTS.md`, and checked against the Makefile.

Alternatives rejected: container by default, re-invoking Make inside the container, a second variable for CI, and leaving slow gates out of the local run.

## Amendment: fast local run

`make ci-full` is the aggregate described above: the environment check and the five ordered stages, the one GitHub runs. `make ci` is now the fast local run: the environment check, the preflight stage, then the static-analysis, tests and contracts stages in parallel (`CI_JOBS`, default 3), and no delivery stage; it prints the success line and says that the delivery stage was skipped. With `CI` set, `make ci` is `make ci-full`, so the workflows and the invariants check that name `make ci` are unchanged. The gates of one stage still run in order and a failing gate stops its stage; each stage prints its output as one block when it finishes. The earlier rejection of parallel stages stands for the gates inside a stage, which share build locks; it is lifted for the three independent stages, whose output is synchronised per stage. `ci-sequential` is an alias of `ci-full`. Leaving the slow gates out of the local run, rejected above, is accepted by the owner's decision of 2026-12-20 for the delivery stage only: it still runs in `make ci-full` and in every pull-request workflow. A local `make build-prod-image` or `make image-scan` builds with thin LTO, while `make ci-full` keeps the production profile, because the load-test stack builds the image again with it. Local runs also scan only the commits since `base_ref` for secrets; GitHub and `make ci-full` keep fat LTO and the full history. `scripts/run-ci-stages.sh` starts the parallel stages instead of the `-j` option of make, because cargo takes its number of jobs from the jobserver of make 4.4 and later. A failing stage does not stop the others, and the last line names every failed stage.
