---
stepsCompleted: [decision, changes, contracts]
bmalphCommand: create-architecture
project_name: 'VilnaCRM User Service'
issue: 474
date: '2026-12-02'
---

# Architecture notes - Supersede sibling refresh tokens on rotation (#474)

Predecessors: [research.md](research.md), [brief.md](brief.md), [prd.md](prd.md)

## Decision

Enforce "at most one active refresh token per session" where tokens are issued, instead of
detecting forks in the handler. Every rotation, normal or grace, supersedes the active tokens of
the session before the new token is saved.

## Changes

```text
src/User/Domain/Repository/AuthRefreshTokenRepositoryInterface.php
    supersedeActiveBySessionId(string $sessionId, DateTimeImmutable $supersededAt): void
src/User/Infrastructure/Repository/MongoDBAuthRefreshTokenRepository.php
    atomic updateMany: sessionId = X, rotatedAt = null, revokedAt = null
    sets rotatedAt = $supersededAt and graceUsed = true; clears the manager only if updated
src/User/Application/Service/RefreshTokenIssuer.php
    issueRotatedTokens calls it with $issuedAt before saving the new token
docs/security.md
    refresh token rotation and reuse detection section
```

- Layers stay Deptrac-clean; no class or directory is added.
- Normal rotation: `markAsRotatedIfActive` already persisted the old token as rotated, so the
  update matches nothing and does not clear the manager. Grace reuse: `markGraceUsedIfEligible`
  already persisted the grace flag of the presented token, so the clear drops no needed change.

## Tests

- Unit: the handler tests expect the call with the session id and the issue time, strictly before
  `save`, and never on theft paths; the repository unit test checks the query shape and the
  conditional clear.
- Integration: only active tokens of the session change; rotated, revoked and other-session
  tokens are untouched.
- Behat: sign in, rotate R0 to R1, reuse R0 in grace (R2), present R1 (401, session revoked,
  CRITICAL log), then present R2 (401).
