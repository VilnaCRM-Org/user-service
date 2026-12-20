# Recorded gate runs

The runs of the gates that the other files of this folder name and that a test name alone does not prove. Each row says what ran, on which commit, and what came out. All runs are local runs in the development sandbox on 2026-12-20 (UTC); CI does not record them. A gate that was not run in this pass is listed as such and has no number.

Source of the numbers: the run logs of the gate worker (`make` output, kept outside the repository), copied here without rounding.

## `make e2e-tests`, three consecutive runs

| Run | Finished (UTC) | HEAD | Duration | Features | Scenarios | Steps | Result |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 05:04 | `0fb66d4f` | 451 s | 42 | 877 | 5,039 | 877 passed, 5,039 passed, 0 failed, 0 skipped |
| 2 | 05:11 | `0fb66d4f` | 435 s | 42 | 877 | 5,039 | 877 passed, 5,039 passed, 0 failed, 0 skipped |
| 3 | 05:19 | `0fb66d4f` | 425 s | 42 | 877 | 5,039 | 877 passed, 5,039 passed, 0 failed, 0 skipped |

An earlier series of three runs, at `a1cfa459` (the head until 04:41), gave the same counts each time: 877 scenarios and 5,039 steps, all passed (670 s, 727 s and 495 s). Story 16.5 had recorded 876 scenarios and 5,024 steps at an earlier commit; those numbers are replaced by these.

After the merge of the security and CI speed work (merge commit `f58213b4`, which adds two scenarios: the code that served as the step-up of an e-mail change cannot sign in, and a password reset unlinks the provider accounts), one run gave 42 features, 879 scenarios (879 passed) and 5,069 steps (5,069 passed), 0 failed, 0 skipped. It is one run, not three; the three-run series above stays at `0fb66d4f`.

This is the evidence of FR-3 and NFR-22 (matrix).

## `make soak-load-tests`, one run

| Date (UTC) | HEAD | Command | Duration | Flows | Result |
| --- | --- | --- | --- | --- | --- |
| 2026-12-20 | `b009b791` | `make soak-load-tests BUILD_IMAGE=0` | 3,113 s | 7: avatar, emailChange, graphqlErrors, mailFlow, notificationPublish, outboxRelay, socialLink | **failed** (exit status 2): the memory of the app grew past a tolerance in 2 flows; the k6 thresholds and checks held in all 7 |

Each flow ran 6 rounds of 60 s at 10 requests per second, 2 of them warm-up; after each round the memory of app, outbox-relay, mail-relay and consumer was sampled. The tolerances are 8,192 KiB from one round to the next and 32,768 KiB over the rounds after the warm-up.

| Flow | Result | App memory in KiB, rounds 1 to 6 |
| --- | --- | --- |
| avatar | failed: `app grew by 9114 KiB in round 3 of avatar (limit 8192)` | 57,538; 55,869; 64,983; 59,412; 56,842; 62,545 |
| emailChange | passed | 63,856; 63,385; 63,436; 63,334; 63,293; 63,375 |
| graphqlErrors | passed | 42,731; 41,410; 40,734; 40,724; 40,683; 40,611 |
| mailFlow | passed | 61,399; 61,480; 61,552; 61,552; 61,511; 61,480 |
| notificationPublish | passed | 61,880; 61,480; 61,480; 61,440; 61,634; 61,573 |
| outboxRelay | failed: `app grew by 61717 KiB in round 4 (limit 8192)`, `by 20562 KiB in round 5`, `by 82279 KiB over the rounds` after round 5 and `by 41134 KiB over the rounds (limit 32768)` after round 6 | 102,359; 103,014; 40,601; 102,318; 122,880; 81,735 |
| socialLink | passed | 41,891; 41,932; 42,045; 42,004; 42,127; 42,147 |

The run used the application image that was already in the local image store (`BUILD_IMAGE=0`), because the image build failed in the sandbox (see below); the commit of that image is not recorded, so the run does not satisfy "a fresh image". NFR-14 therefore stays PARTIAL: the scenarios exist and run, the avatar and outbox-relay (batch registration) flows exceed the memory tolerance of the app, and no passing run is recorded. In the outbox-relay flow the memory of the app falls from 103,014 KiB to 40,601 KiB in round 3 and rises again, a pattern that this record does not explain (a restart of the container and a release of memory by the allocator both fit); it is not proven to be a leak or not to be one.

Release data and the owner's decision. In the full run the avatar flow grew by 9,114 KiB in round 3 (55,869 to 64,983 KiB) and released the memory the next round (59,412 KiB in round 4). The outbox-relay series of the full run is 102,359; 103,014; 40,601; 102,318; 122,880; 81,735 KiB: it rises and falls by tens of MiB between rounds instead of growing. In the recheck run the avatar flow grew by 15,463 KiB in round 5 and −11,121 KiB in round 6, a net of +3,809 KiB over all six rounds, and the outbox-relay flow ended −2,007 KiB net. The owner's decision: this is allocator churn, not a leak; the tolerance stays unchanged (8,192 KiB in one round, 32,768 KiB over the rounds). NFR-14 stays PARTIAL, because no passing `make soak-load-tests` run on a fresh image is recorded.

## Black-box QA run

| Run | Date | Cases | Passed | Failed | Known | Blocked |
| --- | --- | --- | --- | --- | --- | --- |
| harness `tests/qa/run_qa.py`, run `f98fe971` against the QA stack at the head | 2026-12-20 | 965 | 965 | 0 | 0 | 0 |

The report is `specs/621-rust-rewrite/qa/test-report.md`, generated by `tests/qa/gen_docs.py`. Open items it lists: D-06 (a unit test that failed in 1 of 4 runs and was not reproduced) and D-08 (a bare 414 and 431 from the HTTP stack). D-05 (a GraphQL syntax error showed the raw parser dump) was fixed in `7e25a572` and D-07 (response codes missing from the contract snapshot) in `067eb0b5`.

## Other gates at `0fb66d4f`

| Gate | Result |
| --- | --- |
| `make tests-with-coverage` | passed: 5,666 tests run, 5,666 passed, 2 skipped; 29,763 lines with 0 missed; 5,139 functions with 0 missed |
| `make static-analysis` | passed |
| `make format-check` | passed |
| `make docs-check` | passed |
| `make service-checks` | passed |
| `make image-runtime-test` | with the image build: failed in the sandbox before the test, in `cargo install cargo-chef` (exit code 101), five attempts. At `b009b791` with `BUILD_IMAGE=0` on the image already in the local store: passed, 23 checks `ok` (uid 10001, ports, no shell or compiler, read-only root, worker heartbeat checks, healthy web case in the isolated environment) |

## Gates at the merged head `f58213b4`

| Gate | Result |
| --- | --- |
| `make tests-with-coverage` | passed: 5,906 tests run, 5,906 passed, 2 skipped; 30,865 lines with 0 missed; 5,307 functions with 0 missed |
| `make e2e-tests` | passed, one run: 879 scenarios, 5,069 steps |
| `make static-analysis`, `make format-check`, `make docs-check`, `make service-checks`, `make lint-repo`, `make validate-contract-snapshots` | passed |

## Waived CI checks: CodeQL and Qlty (FR-52)

The maintainer waived two required checks of the pull request, CodeQL and the Qlty timeouts, in their words "Ignore this two ci checks then" (relayed by the orchestrator of the session). At `e2c0b83b` CodeQL reports 76 alerts, all triaged as false positives. The waiver is the maintainer's decision, recorded here so that FR-52 does not read as "every required check green": for these two checks it reads "waived by the maintainer". The other required checks are not waived.

## Not run in this pass

`make ci` as a whole, `make mutation-tests` and `make mutation-tests-diff`, `make schemathesis-validate`, `make openapi-diff`, `make graphql-diff`, `make smoke-load-tests`, `make image-scan`, `make build-prod-image` outside `image-runtime-test`, and the scheduled jobs of `.github/workflows/scheduled.yml` (`integration-tests-pooler`, `image-runtime-test`, `database-isolation`, `restart-load-test`).
