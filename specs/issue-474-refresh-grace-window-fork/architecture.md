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
the session after the new token is saved (insert first, then supersede the others).

Correctness: every issuance inserts its token first and supersedes all others afterwards. The last
supersede to run leaves only its own token active, and any token inserted before it is superseded,
so at most one active token remains once every overlapping issuance has finished its supersede step (between one issuance's save and
its supersede two tokens are briefly active). Under true concurrency both tokens can
end up superseded; that fails closed (the next refresh of either trips theft detection and revokes
the session) rather than forking.

## Changes

```text
src/User/Domain/Repository/AuthRefreshTokenRepositoryInterface.php
    supersedeActiveBySessionId(
        string $sessionId, string $exceptTokenId, DateTimeImmutable $supersededAt
    ): void
src/User/Infrastructure/Repository/MongoDBAuthRefreshTokenRepository.php
    updateMany: sessionId = X, rotatedAt = null, revokedAt = null, id != $exceptTokenId
    sets rotatedAt = $supersededAt and graceUsed = true; clears the manager only if updated
src/User/Application/Service/RefreshTokenIssuer.php
    issueRotatedTokens saves the new token, then calls it with the new token id and $issuedAt
docs/security.md
    refresh token rotation and reuse detection section
```

- Layers stay Deptrac-clean; no class or directory is added.
- Normal rotation: `markAsRotatedIfActive` already persisted the old token as rotated, so for a
  session that was never forked the update matches nothing and does not clear the manager.
  Sessions forked before this fix can still hold active siblings; the first rotation after deploy
  supersedes them (and clears the manager), which is intended. Grace reuse: `markGraceUsedIfEligible`
  already persisted the grace flag of the presented token, so the clear drops no needed change.

## Tests

- Unit: the handler tests expect the call with the session id and the issue time, strictly after
  `save`, excluding the saved token's id, and never on theft paths; the repository unit test checks the query shape and the
  conditional clear.
- Integration: only active tokens of the session change; rotated, revoked and other-session
  tokens are untouched, and the excepted active token stays active.
- Behat: sign in, rotate R0 to R1, reuse R0 in grace (R2), present R1 (401, session revoked,
  CRITICAL log), then present R2 (401).
