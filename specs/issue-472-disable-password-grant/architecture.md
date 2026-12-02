---
stepsCompleted: [decision, changes, contracts]
bmalphCommand: create-architecture
project_name: 'VilnaCRM User Service'
issue: 472
date: '2026-12-01'
---

# Architecture notes - Disable the OAuth2 password grant (#472)

Predecessors: [research.md](research.md), [brief.md](brief.md), [prd.md](prd.md)

## Decision

Disable the grant instead of hardening it (ADR-07 and NFR-41 of `specs/auth-2fa-signin/`).
There is one password path, `POST /api/signin`, so lockout and 2FA live in one place.

## Changes

```text
config/packages/league_oauth2_server.yaml   enable_password_grant: false (no env block overrides it)
config/services.yaml                        drop the user_resolve listener registration
src/User/Application/EventListener/UserResolveListener.php   removed (dead: only serves the grant)
OAuthTokenRequestFactory + endpoint text    grant_type pattern/enum without password; no username/password
.github/openapi-spec/spec.yaml              hand-synced with the factory output
docs/user-guide.md                          password curl replaced by the /api/signin flow
```

- Layers stay Deptrac-clean; no class or directory is added.
- Anything left unused after the removal (checked by grep) is removed with it, because Psalm
  flags unused public methods.

## Tests

- Integration: password grant returns 400 `unsupported_grant_type`; client credentials works.
- Behat: Story 4.4 scenarios assert the rejection and that client credentials still works;
  password-grant steps and input classes that become unused are removed.
- Unit: `OAuthTokenRequestFactoryTest` follows the new parameter list; the listener test is removed.
