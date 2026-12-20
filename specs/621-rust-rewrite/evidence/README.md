# Verification evidence pack (story 16.8)

This folder answers one question for the FR/NFR review gate and for QA: for every requirement, where is the proof. It was drafted on 2026-12-19 from the branch `s16-8` and refreshed on 2026-12-20 at the head `82a77a94`. A script checked that each named test function, feature file, make target, workflow job and path exists. The pack names tests; the runs that were made are in [`gate-runs.md`](gate-runs.md) (e2e three times, the QA harness, coverage and the other gates, and what was not run). A test name is the evidence that a behaviour has a test, not that the test passed at the final head.

Status words: READY when the evidence exists and nothing is known to be missing; PARTIAL when the evidence exists in part, the missing part is named in the row; GAP when nothing exists.

## Files

| File | What it holds | READY | PARTIAL | GAP | Other |
| --- | --- | --- | --- | --- | --- |
| [`fr-nfr-matrix.md`](fr-nfr-matrix.md) | One row per FR (53) and NFR (22) of `prd.md` with its evidence | 67 | 8 | 0 | |
| [`gate-runs.md`](gate-runs.md) | The recorded runs: `make e2e-tests` three times, `make soak-load-tests`, the QA run of 965 cases, coverage and the other gates | | | | |
| [`php-test-map.md`](php-test-map.md) | Every PHPUnit class under `tests/Unit` and `tests/Integration` of `main` (842: 782 unit, 60 integration) mapped to the Rust tests | 810 mapped (606 MAPPED, 204 REPLACED) | 0 | 0 | 32 NONE, each with its reason |
| [`security-guards.md`](security-guards.md) | The 21 UR-SEC rows with their tests, and the mutation evidence of the FR-6 guards, the expiry predicate and the owner-only rule | 25 (21 rows, 4 guards) | 8 (guards) | 0 | |
| [`disposition.md`](disposition.md) | Every open issue and pull request of `VilnaCRM-Org/user-service` except #620 (58 rows) with its disposition and the list to close after merge | 58 rows | 0 | 0 | 41 fixed by the rewrite, 10 obsolete, 4 still apply, 3 out of scope |

## The rows that are not READY

- Matrix: FR-9, FR-10, FR-28, FR-45, FR-50, FR-52, NFR-2, NFR-14 (PARTIAL; each row names what is missing).
- Security guards: the mutation proof of eight guard rows (refresh rotation, refresh supersede, recovery-code use, pending-2FA consume, e-mail-change consume, social-unlink tombstone, the SQL expiry predicate and the reaper sweep). The tests exist, including the 8-writer tests of the supersede and the passkey-credential guards. The mutation record of commit `735e0673` has no result for shards 0, 1 and 7 of 8, and no mutation run after the later commits that target the survivors is recorded. Mutation testing is on demand plus scheduled since 2026-12-20, no longer a stage of `make ci`.

## What is still to do

- Run `cargo mutants --shard 7/8` (and 0/8, 1/8) at the final head and update `security-guards.md` (NFR-2, FR-50).
- Copy the list "To close after merge" of `disposition.md` into the PR description.
- Run `make ci` at the final head and record the review gate and the CI result on the pull request (FR-52).
- Explain the memory growth of the app in the avatar and outbox-relay soak flows (the soak run of 2026-12-20 failed on it, `gate-runs.md`), then record one passing `make soak-load-tests` run on a fresh image (NFR-14).
- Add a test for the per-IP password-reset limit (FR-45) and decide whether the 24 text id columns are converted to `uuid` (FR-10).
