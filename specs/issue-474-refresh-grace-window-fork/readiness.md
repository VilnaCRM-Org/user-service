---
stepsCompleted: [document-discovery, validation]
bmalphCommand: implementation-readiness
project_name: 'VilnaCRM User Service'
issue: 474
date: '2026-12-02'
---

# Implementation Readiness - Supersede sibling refresh tokens on rotation (#474)

## Result

PASS - ready for implementation.

## Alignment checks

- Every acceptance criterion of the issue maps to an FR in `prd.md`: one active token after a grace
  reuse (FR-1), detection on the superseded token (FR-2), the legitimate retry (FR-3) and a
  regression test (FR-4).
- The decision keeps the grace window semantics of Story 3.2 and changes no error code or audit
  event of theft detection.
- The change adds no production class and no directory, so Deptrac and code-organization rules hold.
- Each rule is testable: unit tests pin the call arguments and order, the integration test pins the
  update filter, and Behat pins the end-to-end exploit.

## Known warnings

- The `clear()` in the new repository method runs only when documents were updated; the flows that
  call it have already persisted their changes atomically, so no pending change is lost.
- Docker is unavailable in the authoring environment: unit, integration, Behat, Infection and the
  other gates run in CI.
