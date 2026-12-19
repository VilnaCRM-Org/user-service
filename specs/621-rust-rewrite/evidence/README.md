# Verification evidence pack (story 16.8)

This folder answers one question for the FR/NFR review gate and for QA: for every requirement, where is the proof. It was drafted on 2026-12-19 from the branch `s16-8`, which holds the tree of story 16.7 and the later merges. Nothing in it was run: the pack names tests, gates and jobs, and a script checked that each named test function, feature file, scenario, make target, workflow job and path exists. Whether the tests pass at the final head is the `make ci` criterion of the story.

## Files

| File | What it holds | READY | GAP | Other |
| --- | --- | --- | --- | --- |
| [`fr-nfr-matrix.md`](fr-nfr-matrix.md) | One row per FR (53) and NFR (22) of `prd.md` with its evidence | 69 | 6 | |
| [`php-test-map.md`](php-test-map.md) | Every PHPUnit class under `tests/Unit` and `tests/Integration` of `main` (842: 782 unit, 60 integration) mapped to the Rust tests | 810 mapped (606 MAPPED, 204 REPLACED) | 0 | 32 NONE, each with its reason |
| [`security-guards.md`](security-guards.md) | The 21 UR-SEC rows with their tests, and the mutation evidence of the FR-6 guards, the expiry predicate and the owner-only rule | 25 (21 rows, 4 guards) | 8 (guards) | |
| [`disposition.md`](disposition.md) | Every open issue and pull request of `VilnaCRM-Org/user-service` except #620 (58 rows) with its disposition and the list to close after merge | 58 rows | 0 | 41 fixed by the rewrite, 10 obsolete, 4 still apply, 3 out of scope |

READY and GAP in total over the matrix and the security file: 94 READY, 14 GAP.

## The GAP rows in one place

- Matrix: FR-7, FR-50, FR-52, NFR-2, NFR-14, NFR-22.
- Security guards: the mutation proof of six FR-6 guards (refresh rotation, refresh supersede, recovery-code use, pending-2FA consume, e-mail-change consume, social-unlink tombstone), of the SQL expiry predicate and of the reaper sweep (8 rows). The cause is the same for most: the mutation record of commit `735e0673` has no result for shards 0, 1 and 7 of 8, and shard 7 holds the persistence files of those guards.

## What is still to do

- Run `cargo mutants --shard 7/8` (and 0/8, 1/8) at the final head, kill the survivors listed in `security-guards.md`, and update that file.
- Copy the list "To close after merge" of `disposition.md` into the PR description.
- Run `make ci` at the final head and record the result, then run the black-box QA pass.
- Run `make soak-load-tests` on a fresh image and record that the thresholds are met (NFR-14).
- Run three consecutive `make e2e-tests` at the final head (NFR-22).
