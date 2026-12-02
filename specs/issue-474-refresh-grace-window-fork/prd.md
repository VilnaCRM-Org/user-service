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

| Id   | Requirement                                                                                                                         | Issue AC                              |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| FR-1 | After a grace-window reuse the session has exactly one active refresh token: the newly issued one.                                  | No forked chains                      |
| FR-2 | A token superseded by FR-1 that is presented later triggers theft detection: the session and all its tokens are revoked.            | Reuse of the victim token is detected |
| FR-3 | The legitimate retry of a rotation whose response was lost still returns 200 with a new token pair.                                 | No regression of the grace window     |
| FR-4 | Unit, repository integration and Behat tests prove FR-1 to FR-3, including that the attacker's token is rejected after revocation.  | Regression test proves the fix        |

## Non-functional requirements

| Id    | Requirement                                                                                                                                  |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| NFR-1 | Atomicity: the supersede step is one MongoDB `updateMany` filtered on `rotatedAt` and `revokedAt` being null, so concurrent requests cannot interleave a read-modify-write. |
| NFR-2 | Performance: one extra `updateMany` per rotation, on the indexed `sessionId` field, and no extra read.                                        |
| NFR-3 | Consistency: stale managed documents are cleared (`documentManager->clear`) only when a document was updated, so they are never flushed back. |
| NFR-4 | Security: closes the session fork; revocation, audit log and error codes of theft detection are unchanged.                                    |
| NFR-5 | Quality: 100% line coverage, Infection MSI stays 100%, Psalm, Deptrac and PHP Insights unchanged.                                             |

> Assumption: marking the superseded token grace-used (not only rotated) is what makes its next
> use theft inside the grace window as well as after it.
