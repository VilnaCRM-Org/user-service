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
  classes use the existing `Command`, `CommandHandler`, `Controller`, `DTO`, `Factory`,
  `Provider`, `Resolver`, `Entity`, `Exception`, `Event`, `Repository`, `Validator` directories.
  `SocialIdentityUnlinker` joins `SocialIdentityLinker` in the `Service` directory that
  `src/OAuth/Application` already had before this change; no directory or suffix was added.
- The security rules (state bound to user and flow cookie, no tokens from a link, sudo mode,
  last-method protection, tombstone) are individually testable and covered by scenarios.

## Known warnings

- `hasPassword` comes from #547; exposing and flipping it belongs to #518. The unlink guard
  treats an unbackfilled (null) value as no known password, so it fails safe (see
  `architecture.md`).
- Starting a link needs a recent sign-in (5 minutes). The CRM must handle
  `403 Re-authentication required.` by asking the user to sign in again.
- The cookie `SameSite=Lax` flow binding requires the CRM and the API to be same-site for the
  `Set-Cookie` of the start call to be accepted (same assumption as the existing sign-in flow).
- GraphQL rate limiting matches the full mutation field names (`signInUser`, `signOutUser`,
  `unlinkSocialIdentityUser`); the unlink mutation uses its own `social_unlink` limiter.
- Docker is unavailable in the authoring environment: Behat, integration tests, Infection and
  snapshot generation run in CI.
