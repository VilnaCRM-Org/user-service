# 0008. Tests, coverage and mutation

Planning decisions: AD-23 (test doubles and fault injection), AD-24 (coverage and mutation scoping), DD-09 (mutation testing cadence).

## Context

The template promises that every gate can fail: 100% line and function coverage and no surviving mutant over all production source. Adapters can only be observed against real PostgreSQL, and tests must be able to force a dependency to fail without stopping a container.

## Decision

Test doubles are hand-written fakes in the workspace crate `test-support`, which depends on Domain crates only. Domain crates keep the few fakes they need in their own `tests.rs` files. The end-to-end suite builds the production wiring with real adapters and replaces one health probe with a failing stub to simulate an outage. Every scenario gets its own PostgreSQL database, and a new application instance is built per request, which also shows statelessness. There are no mocking libraries and no containers started by tests.

Coverage is measured over the unit and integration suites in one run and gates 100% of lines and functions, with no ignore patterns; files named `tests.rs`, directories named `tests` and build scripts are absent from the report by construction. The end-to-end suite is not instrumented. Mutation testing covers every production source file, excluding only `main.rs`, build scripts and test files, each with its reason in the scope record. Each mutant is judged by the unit and integration tests of its own crate. A surviving or timed-out mutant fails the gate, and a mutant that does not compile is not counted.

Since 2026-12-20 (owner decision, the gate was too slow) neither pull requests nor the local full check run mutation: `make mutation-tests-diff` and `make mutation-tests` are on-demand targets. A nightly run on `main` (weekly until 2026-12-26) covers the full scope in rounds (`scripts/ci/mutation-plan.sh`): since the scope outgrew one run (about 7,000 mutants, 20 to 70 s for a heavy one), each run splits it into parts of at most 30 mutants and tests 24 of them, 8 at a time, chosen by the night (it changes at 12:00 UTC, so a late start stays in its night), so consecutive nights cover consecutive parts and the round starts again after the last one, after about 10 nights. A scope of 24 parts or fewer is tested whole. A part is that small so that its job ends within the 45 minutes of NFR39: about 6 minutes of set-up and baseline, then up to 70 s for a heavy mutant. A part that already passed on the same commit is left out, so an unchanged `main` is not tested twice; a run started by hand leaves out nothing. A pull-request run of the plan script would keep shards of about 150 mutants of the changed code, between one and eight.

## Consequences

Mutation and integration tests need the backing services. The tool environment must not carry a target directory override or build-warning denial, or mutants become unviable and gaps go unreported. Logic must not sit in the body of an `#[async_trait]` method, where coverage and complexity tools are blind. Code that only the end-to-end suite would exercise does not exist. The exclusion records are protected, so weakening a scope needs the approval label.

A surviving mutant may show only days after the change that let it in, and one night proves only its own parts. A green night therefore does not close the issue of a red one. When the number of mutants changes, the part boundaries and the place of the rotation move, so a round may repeat some mutants and reach others one round later.

Alternatives rejected: mocking libraries, fakes behind cargo features, excluding adapters from mutation, counting the end-to-end run towards coverage, a full mutation run on every pull request and a fixed shard count.
