# Implementation readiness: user-service in Rust (#621)

Cross-check of `product-brief.md`, `prd.md`, `architecture.md` and `epics.md` for bundle `specs/621-rust-rewrite/`.

## 1. Brief to PRD

| Brief item | PRD | Result |
| --- | --- | --- |
| SC-1 contract parity | FR-1, FR-2, NFR-11 | covered |
| SC-2 813 scenarios (877 at the head) | FR-3, NFR-22 | covered |
| SC-3 PHP tests ported, template gates | FR-51, NFR-1, NFR-2, NFR-3 | covered |
| SC-4 open issues dispositioned | FR-49 and the disposition table (58 rows) | covered |
| SC-5 security fixes with tests | FR-50 and the UR-SEC rows (21) | covered |
| SC-6 review gate, QA, CI | FR-52 | covered |
| SC-7 no AWS or legacy stack | NFR-8 | covered |
| Out of scope (data move, cluster install, gateway limiter move, human rehearsals) | `## Product Scope` table | consistent |

Every issue acceptance criterion maps to at least one FR (table "Issue acceptance criteria" in `prd.md`).

## 2. PRD to stories

| Requirement | Stories |
| --- | --- |
| FR-1 | 2.10, 16.1, 16.2 |
| FR-2 | 2.11, 16.1 |
| FR-3 | 1.7, feature owners, 16.5 |
| FR-4 | 3.2, 6.1, 6.4 |
| FR-5 | 3.3 |
| FR-6 | 3.5, 7.1, 8.2, 10.1, 11.3 |
| FR-7 | 3.5, 13.3, 15.3 |
| FR-8 | 2.1 |
| FR-9 | 2.1, 15.3 |
| FR-10 | 2.1, 3.3 |
| FR-11 | 2.2 |
| FR-12 | 13.2 |
| FR-13 | 2.3, 13.1 |
| FR-14 | 2.6, 6.1 |
| FR-15 | 2.2, 2.3, 13.5 |
| FR-16 | 2.13 |
| FR-17 | 1.5, 3.4 |
| FR-18 | 2.9, 15.5 |
| FR-19 | 2.9 |
| FR-20 | 2.9, 13.4 |
| FR-21 | 2.4, 4.1, 10.3, 13.5 |
| FR-22 | 2.8 |
| FR-23 | 1.5, 2.10, 14.1 |
| FR-24 | 2.7, 12.1, 12.2 |
| FR-25 | 2.12, 14.3 |
| FR-26 | 2.3, 15.3 |
| FR-27 | 15.2, 15.8 |
| FR-28 | 15.7 |
| FR-29 | 15.5 |
| FR-30 | 15.6 |
| FR-31 | 5.1, 5.2, 5.3, 5.4 |
| FR-32 | 3.4, 14.4 |
| FR-33 | 3.2, 6.2, 8.2, 9.1 |
| FR-34 | 7.1, 7.2, 7.3 |
| FR-35 | 2.10 |
| FR-36 | 5.1, 16.2 |
| FR-37 | 11.1, 11.2, 11.3 |
| FR-38 | 3.5, 4.2 |
| FR-39 | 4.1 |
| FR-40 | 6.3, 14.4 |
| FR-41 | 2.10, 5.2, 14.2 |
| FR-42 | 2.11 |
| FR-43 | 8.1, 8.2, 8.3 |
| FR-44 | 10.1, 10.2, 10.3, 10.4 |
| FR-45 | 9.1, 9.2 |
| FR-46 | 4.1, 4.2, 4.3 |
| FR-47 | 2.5, 14.6 |
| FR-48 | 16.6, 16.7 |
| FR-49 | 16.8 |
| FR-50 | 16.8 and the UR-SEC owners |
| FR-51 | every story (test map in the DoD), 16.8 |
| FR-52 | 16.4, 16.8 |
| FR-53 | 6.2, 6.3, 6.5, 8.1 |
| NFR-1, NFR-2, NFR-3 | every story (DoD), 1.3, 16.8 |
| NFR-4 | 15.1 |
| NFR-5 | 1.5, 13.5 |
| NFR-6 | 15.2, 15.7, 16.3 |
| NFR-7 | 15.4 |
| NFR-8 | 1.6, 16.4, 16.6 |
| NFR-9 | 1.3, 16.4, 16.6 |
| NFR-10 | 16.4 |
| NFR-11 | 16.1, 16.4 |
| NFR-12 | 16.3 |
| NFR-13 | 16.4 |
| NFR-14 | 16.3 |
| NFR-15 | 15.4 |
| NFR-16 | 1.6 |
| NFR-17 | 1.3, 16.7 |
| NFR-18 | every story (Constraints) |
| NFR-19 | 16.4 |
| NFR-20 | 1.6, 2.3 |
| NFR-21 | 15.5 |
| NFR-22 | 1.7, 16.5 |

All 53 FRs and 22 NFRs have at least one story; every story traces to at least one requirement (stories 1.1 to 1.7 trace to NFR-1 to NFR-3, NFR-9, NFR-17 and FR-3 as the foundation they need).

## 3. Feature-file ownership

36 PHP feature files with 813 scenarios; each file is named in the Owns line of exactly one story (checked by script against the `features/` tree of `main`); story 16.5 runs all of them together three times. At the head the tree holds 42 files, 877 scenarios and 5,039 steps. The feature change register in `prd.md` started empty and now lists the added files, the added scenario of `session_lifecycle.feature` and the three files edited for the no-legacy scan (`git diff --stat origin/main HEAD -- features` lists exactly these 11 files).

## 4. Dependency order

- 82 stories in 16 epics; ids ascend in file order; every `Depends on:` id names an earlier story (checked by script).
- Stories 1.1, 1.2 and 1.3 have `Depends on: none` and can start together after the bootstrap commit; after Epic 1, the platform stories of Epic 2 are mostly independent of each other, and Epics 3 to 12 branch into parallel lanes (OAuth, registration, 2FA, reset, passkeys, social, avatars).
- The longest chain: 1.3 → 1.5 → 2.10 → 2.11 → 2.12 → 4.1 → 7.2 → 7.3 → 8.1 → 8.2 → 8.3 → 11.3 → 13.2 → 14.x → 16.1 → 16.5 → 16.6 → 16.7 → 16.8.

## 5. Architecture checks

- `## Tech Stack` names only the toolchain (1.100.1, edition 2024) and crates.
- `## Constraints` holds part (a) with `(#621)` and the `story N.M` subject form first, part (b) with the ten `make.*` keys resolved to targets of the same name second, then eight one-line constraints; it is under the 4,500-character limit.
- Story-1 rule: `identity/user` and `identity/oauth` are absent from any `[workspace].members` (the repository has no Cargo workspace before the bootstrap commit), so stories 1.1 and 1.2 scaffold them with C1 to C12 as criteria and `Depends on: none`; every story using either context depends on them through 1.5.
- Every new component is placed in `<group>/<context>` and a layer in section 2 of `architecture.md`.
- Protected configuration changes are confined to stories 1.3 and 16.6.

## 6. Findings

| # | Finding | Artifact | Status |
| --- | --- | --- | --- |
| F1 | The issue counts 37 feature files; the tree has 36 with the stated 813 scenarios. | product-brief.md | closed: recorded as an assumption, SC-2 uses 36 |
| F2 | The password grant is already rejected on `main`, so the "only intended contract change" is behavioural and already true; no snapshot or feature change follows. | prd.md, research.md | closed: recorded; any snapshot difference is treated as a defect |
| F3 | Contract diffs against `main` cannot pass before all routes exist. | architecture.md | closed: reported, not blocking, until 16.1 (Constraints) |
| F4 | The e2e gate would fail on files whose stories have not landed. | epics.md 1.7 | closed: enabled-features allow-list, removed in 16.5 |
| F5 | The bootstrap import precedes the scaffold stories but is not a story. | epics.md, run-summary.md | closed: made by the orchestrator, as `/rs-sdlc-new-service` makes its import commit |
| F6 | `.claude/rust-sdlc.yml` does not exist yet in the repository; the ten dispatch keys were resolved from the derived template's Makefile targets and the sibling profile. | architecture.md | closed: story 16.7 runs `/rs-sdlc-setup`; until then the targets of the same name are used |
| F7 | Parts of #611, #613, #614 and UR-NFR-03, -04, -15 need the cluster or humans. | prd.md | closed: deferred with reasons in `## Product Scope` |
| F8 | Password hashing bcrypt (user decision) differs from the mapping's Argon2id recommendation. | research.md | closed: decision recorded |

Every finding is closed.

Verdict: ready
