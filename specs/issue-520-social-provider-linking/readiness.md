---
stepsCompleted: [document-discovery, validation]
bmalphCommand: implementation-readiness
project_name: 'VilnaCRM User Service'
issue: 520
date: '2026-11-28'
---

# Implementation Readiness - Social provider linking (#520)

## Result

PASS - ready for implementation.

## Alignment checks

- Every acceptance criterion of the issue maps to an FR in `prd.md` and to a Behat scenario.
- The architecture keeps Domain framework-free and adds no new class-type directory: new
  classes use `Command`, `CommandHandler`, `Controller`, `DTO`, `Factory`, `Provider`,
  `Resolver`, `Service`, `Entity`, `Exception`, `Event`, `Repository`, `Validator`.
- The security rules (state bound to user and flow cookie, no tokens from a link, sudo mode,
  last-method protection, tombstone) are individually testable and covered by scenarios.

## Known warnings

- `hasPassword` is introduced here with default `true`; flipping it and exposing it belongs to
  #518. Existing social-created accounts need an operator backfill (see `architecture.md`).
- Starting a link needs a recent sign-in (5 minutes). The CRM must handle
  `403 Re-authentication required.` by asking the user to sign in again.
- The cookie `SameSite=Lax` flow binding requires the CRM and the API to be same-site for the
  `Set-Cookie` of the start call to be accepted (same assumption as the existing sign-in flow).
- GraphQL rate limiting matches mutation field names; existing entries (`signOut`, `signIn`)
  do not match the `...User` field names (see PR description).
- Docker is unavailable in the authoring environment: Behat, integration tests, Infection and
  snapshot generation run in CI.
