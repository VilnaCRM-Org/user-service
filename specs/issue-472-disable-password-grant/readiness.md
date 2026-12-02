---
stepsCompleted: [document-discovery, validation]
bmalphCommand: implementation-readiness
project_name: 'VilnaCRM User Service'
issue: 472
date: '2026-12-01'
---

# Implementation Readiness - Disable the OAuth2 password grant (#472)

## Result

PASS - ready for implementation.

## Alignment checks

- Every acceptance criterion of the issue maps to an FR in `prd.md`: the closed exploit path
  (FR-1, FR-3), no regression of other grants (FR-2) and a regression test (FR-4).
- The decision matches `specs/auth-2fa-signin/` (ADR-07, NFR-41, Story 4.4) and the docs that
  already claim the grant is disabled; no artifact contradicts an upstream one.
- The change adds no class and no directory, so Deptrac and code-organization rules hold.
- Each security rule is testable: the 400 `unsupported_grant_type` response has integration and
  Behat coverage; `client_credentials` has integration and Behat coverage, and `authorization_code`
  and `refresh_token` have Behat coverage.

## Known warnings

- Clients that still use `grant_type=password` break by design and must use `POST /api/signin`.
- The issue's side suggestion (limiter keyed on the target user) is out of scope.
- Docker is unavailable in the authoring environment: Behat, integration tests, Infection and
  the OpenAPI export run in CI; `spec.yaml` is edited by hand to match the factory.
