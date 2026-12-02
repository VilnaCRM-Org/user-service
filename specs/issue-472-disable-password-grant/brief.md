---
stepsCompleted: [problem, users, scope]
bmalphCommand: create-brief
project_name: 'VilnaCRM User Service'
issue: 472
date: '2026-12-01'
---

# Product Brief - Disable the OAuth2 password grant (#472)

Predecessor: [research.md](research.md)

## Problem

A password alone yields access and refresh tokens at `POST /api/oauth/token`. That path has no
account lockout, no failure telemetry and no second factor, so it defeats both controls that
`POST /api/signin` enforces (CWE-287, CWE-307, CWE-308).

## Users

First-party clients that still call the token endpoint with `grant_type=password`, and
operators who rely on the lockout and 2FA guarantees.

## Outcome

- Passwords authenticate only through `POST /api/signin`.
- `client_credentials`, `authorization_code` and `refresh_token` keep working.
- The API contract and the docs no longer advertise or instruct use of the password grant; the
  docs state that `grant_type=password` is rejected and point clients to `/api/signin`.

## Out of scope

- Keying the `oauth_token` limiter on something other than the client id.
- Changing `/api/signin` behaviour.
