---
stepsCompleted: [problem, users, scope]
bmalphCommand: create-brief
project_name: 'VilnaCRM User Service'
issue: 474
date: '2026-12-02'
---

# Product Brief - Supersede sibling refresh tokens on rotation (#474)

Predecessor: [research.md](research.md)

## Problem

Re-presenting a rotated refresh token inside the grace window issues a new token without retiring
the one issued earlier. Two unrotated chains then live on one session, so a stolen token yields a
permanent parallel session that reuse detection cannot see (CWE-613, Insufficient Session Expiration).

## Users

Signed-in users whose refresh token leaks, and operators who rely on rotation with reuse detection.

## Outcome

- A session has at most one active refresh token at any time.
- A token that a grace reuse superseded trips theft detection on its next use and revokes the
  whole session.
- A client that retries after a lost rotation response still succeeds.

## Out of scope

- Changing the length of the grace window.
- Changing how the first token of a session is issued.
