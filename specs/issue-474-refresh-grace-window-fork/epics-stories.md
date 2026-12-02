---
stepsCompleted: [epics, stories, dispatch]
bmalphCommand: create-epics-stories
project_name: 'VilnaCRM User Service'
issue: 474
date: '2026-12-02'
---

# Epics and stories - Supersede sibling refresh tokens on rotation (#474)

Predecessors: [prd.md](prd.md), [architecture.md](architecture.md)

## Epic 1 - Close the grace-window session fork

| Story                  | Scope                                                                                                               | Dispatch         |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------- | ---------------- |
| 1.1 Supersede on issue | Repository method and Mongo implementation, issuer save-then-supersede call, unit tests (FR-1, FR-2, NFR-1..NFR-3). | independent      |
| 1.2 Repository tests   | Integration test for the active-only update and unit test for the query shape (FR-1, NFR-5).                        | dependent on 1.1 |
| 1.3 Behat regression   | Fork scenario next to the Story 3.2 grace scenarios and its step (FR-2, FR-3, FR-4).                                | dependent on 1.1 |
| 1.4 Docs               | `docs/security.md` single-active-token invariant (NFR-4).                                                           | independent      |

Each story is done when its tests pass and the quality gates of `AGENTS.md` are green in CI.
