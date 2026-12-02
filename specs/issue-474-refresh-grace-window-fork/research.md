---
stepsCompleted: [codebase-discovery, security-analysis]
bmalphCommand: technical-research
project_name: 'VilnaCRM User Service'
issue: 474
date: '2026-12-02'
---

# Research - Refresh-token grace reuse forks the session (#474)

> Assumption: delivery scale is SMALL. The change adds one repository method, one call in an
> existing service and tests; it adds no class, route, collection or directory.

## What exists

- `RefreshTokenCommandHandler::handleGraceWindowReuse` accepts a rotated token R0 once inside the
  grace window (`markGraceUsedIfEligible`) and calls `RefreshTokenIssuer::issueRotatedTokens`.
- The normal rotation already marked R0 rotated (`markAsRotatedIfActive`) and issued the successor
  R1. The grace reuse issues another token R2 and never touches R1.
- `RefreshTokenTheftDetector::respondToTheft` revokes the session and all its tokens; it runs only
  when a rotated token is presented outside the grace window, twice, or with a later rotation.

## Exploit

1. The victim rotates R0 to R1.
2. An attacker holding R0 presents it inside 60 seconds and receives R2 (200).
3. R1 and R2 are both active on the same session. Each rotates independently from then on, and no
   rotated token is ever replayed, so reuse detection never fires: the session is forked forever.

## Options

| Option                                         | Result                                                                         |
| ---------------------------------------------- | ------------------------------------------------------------------------------ |
| Compare rotation chains in the handler         | Complex, racy across requests, and needs reads of every token per refresh.     |
| Supersede active siblings on issue (chosen)    | Save first, then one `updateMany` of the others; holds for every issuing path. |
| Refuse the grace reuse when a successor exists | Breaks the legitimate lost-response retry that the grace window is for.        |

## Findings

- After the fix, the grace reuse marks R1 rotated and grace-used. When the victim presents R1,
  `consumeGraceWindow` fails (`double_grace_use`) inside the window, or the grace check fails
  (`grace_period_expired`) after it. The session, including R2, is revoked.
- The lost-response retry still works: that client never held R1, so nothing presents it.
- In the normal rotation the old token is already rotated in the database, so the update matches
  nothing and no managed document is cleared.
- `IssuedSessionFactory` creates the first token of a new session and `OtherSessionsRevoker` only
  revokes; neither can create a second active token on an existing session.
