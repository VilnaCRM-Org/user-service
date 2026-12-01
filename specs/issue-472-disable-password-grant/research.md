---
stepsCompleted: [codebase-discovery, security-analysis]
bmalphCommand: technical-research
project_name: 'VilnaCRM User Service'
issue: 472
date: '2026-12-01'
---

# Research - OAuth2 password grant bypasses lockout and 2FA (#472)

> Assumption: delivery scale is SMALL. The change removes a feature and touches configuration,
> one listener, tests, the OpenAPI factory and docs; it adds no class, route or collection.

## What exists

- `config/packages/league_oauth2_server.yaml` sets `enable_password_grant: true`.
- `UserResolveListener::onUserResolve` is the only listener of
  `league.oauth2_server.event.user_resolve`. It does `findUserByEmail` plus a password verify.
  It never calls the lockout provider, records no failure and ignores `isTwoFactorEnabled()`.
- `POST /api/signin` goes through `UserCredentialValidator` (atomic lockout, per-email and
  per-IP limiters, dummy-hash timing defense) and `SignInCommandHandler` (2FA returns only a
  `pending_session_id`).
- `UnsupportedTypeFactory` already documents `400 unsupported_grant_type` on the token endpoint.
- `specs/auth-2fa-signin/` already decided this: ADR-07, NFR-41 and Story 4.4 disable the grant;
  `docs/security.md` and `docs/advanced-configuration.md` already state it is disabled.

## Options

| Option                                  | Result                                                              |
| --------------------------------------- | ------------------------------------------------------------------- |
| Harden the listener (lockout + 2FA)     | Duplicates sign-in logic in a second path; two paths to keep equal. |
| Disable the grant (chosen)              | One password path; OAuth 2.1 removes ROPC; matches ADR-07.          |

## Findings

- Disabling the grant makes league answer `400 unsupported_grant_type` before any user lookup.
- Nothing else dispatches the user-resolve event, so the listener and its registration become
  dead code, and Psalm would flag the orphaned class.
- The Schemathesis request body for the token endpoint is built from `OAuthTokenRequestFactory`
  and pins `grant_type: password`; it must move to a supported grant.
- The load test `oauth.js` already uses `client_credentials`.
