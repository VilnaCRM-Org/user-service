---
stepsCompleted: [requirements, traceability]
bmalphCommand: create-prd
project_name: 'VilnaCRM User Service'
issue: 474
date: '2026-12-02'
---

# PRD - Supersede sibling refresh tokens on rotation (#474)

Predecessors: [research.md](research.md), [brief.md](brief.md)

## Functional requirements

| Id   | Requirement                                                                                                                                                                   | Issue AC                              |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| FR-1 | Once a grace-window reuse completes the session has at most one active refresh token: the newly issued one (none if a concurrent issuance superseded it, which fails closed). | No forked chains                      |
| FR-2 | A token superseded by FR-1 that is presented later triggers theft detection: the session and all its tokens are revoked.                                                      | Reuse of the victim token is detected |
| FR-3 | The legitimate retry of a rotation whose response was lost still returns 200 with a new token pair.                                                                           | No regression of the grace window     |
| FR-4 | Unit, repository integration and Behat tests prove FR-1 to FR-3, including that the attacker's token is rejected after revocation.                                            | Regression test proves the fix        |

## Non-functional requirements

| Id    | Requirement                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| NFR-1 | Atomicity and ordering: every document update is atomic and no step is a read-modify-write. Issuance saves the new token first, then supersedes every other active token of the session (`updateMany` filtered on `rotatedAt` and `revokedAt` being null and `id` not equal to the new token). The last supersede to run leaves only its own token active and any token inserted before it is superseded, so at most one active token remains once the issuances complete (two are briefly active between one issuance's save and its supersede); under true concurrency both may end up superseded, which fails closed (theft detection) instead of forking. |
| NFR-2 | Performance: one extra `updateMany` per rotation, on the indexed `sessionId` field, and no extra read.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| NFR-3 | Consistency: stale managed documents are cleared (`documentManager->clear`) only when a document was updated, so they are never flushed back.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| NFR-4 | Security: closes the session fork; revocation, audit log and error codes of theft detection are unchanged.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| NFR-5 | Quality: 100% line coverage, Infection MSI stays 100%, Psalm, Deptrac and PHP Insights unchanged.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

> Assumption: marking the superseded token grace-used (not only rotated) is what makes its next
> use theft inside the grace window as well as after it.
