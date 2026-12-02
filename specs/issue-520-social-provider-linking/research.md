---
stepsCompleted: [codebase-discovery, security-analysis]
bmalphCommand: technical-research
project_name: 'VilnaCRM User Service'
issue: 520
date: '2026-11-28'
---

# Research - Link, list and unlink social sign-in providers (#520)

> Assumption: delivery scale is FULL. The issue adds a REST endpoint, GraphQL query and
> mutation, a new collection, a new field on `User`, two domain events and two rate
> limiters, and it changes the OAuth callback contract.

## What exists

- `OAuthInitiateController` builds a flow from the provider name only. The flow state
  (`OAuthStatePayload`, Redis, single use, TTL `OAUTH_STATE_TTL_SECONDS`) holds the
  provider, PKCE verifier, the SHA-256 of the flow-binding cookie and the redirect URI.
  `RedisOAuthStateRepository::validateAndConsume` consumes the state atomically (Lua) and
  rejects a provider mismatch or a cookie hash mismatch.
- `OAuthCallbackController` -> `HandleOAuthCallbackCommandHandler` always resolves a user
  through `OAuthUserResolver` (existing identity, e-mail auto-link, or a new user) and
  always issues a session or a pending 2FA challenge.
- `social_identities` already has the unique indexes `(provider, provider_id)` and
  `(user_id, provider)`. `SocialIdentityRepositoryInterface` has no list or delete.
- `/api/auth/social` is `PUBLIC_ACCESS` in `security.yaml`; every other `/api/` path
  requires `ROLE_USER`.
- GraphQL mutations of the auth family are declared on `AuthPayload` with `shortName: User`
  (`signOutUser`, `regenerateRecoveryCodesUser`). The rate-limit resolver for GraphQL matches
  the mutation field name.
- Sudo mode lives in the shared `StepUpAuthenticationValidator` (`assertRecentSignIn` with a
  300 second window, `assertSecondFactor`, `assertStepUp`), used by
  `RegenerateRecoveryCodesCommandHandler`, `SetPasswordCommandHandler` and
  `UpdateUserAuthorizationValidator`: the session must have been created within 300 seconds,
  otherwise `AccessDeniedHttpException('Re-authentication required.')`. Link start and unlink
  reuse it.
- Accounts created by social sign-in get `bin2hex(random_bytes(32))` as password
  (`OAuthUserFactory`). Nothing records that the owner does not know it. #518 plans a
  `hasPassword` flag for the same reason.
- `FrontendUrlFactory` and `FRONTEND_BASE_URL` come from #512 (PR 512).

## Security analysis

| Threat                                                                                                                | Control                                                                                                                                                      |
| --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Login-CSRF / linking the attacker's provider account to the victim (or the victim's provider account to the attacker) | State is single use, tied to the user id and to the flow cookie hash. The cookie is HttpOnly and `Path=/api/auth/social`; another browser cannot present it. |
| Account takeover by linking an identity already bound elsewhere                                                       | Callback refuses it before writing; unique indexes are the last line.                                                                                        |
| Stolen access token used to add a persistent attacker-controlled login method                                         | Start requires a recent sign-in (sudo mode).                                                                                                                 |
| Unlinking leaves the account without any way to sign in                                                               | Refused when the user has no other identity and no known password.                                                                                           |
| Sign-in silently undoes an unlink through the e-mail auto-link                                                        | An explicit unlink is remembered (`social_identity_unlinks`); auto-link refuses with `social_identity_unlinked`.                                             |
| Link used to mint tokens                                                                                              | The link callback returns a redirect only; no tokens, no cookies.                                                                                            |
| Provider account id leaked through the list                                                                           | The read model carries only `provider`, `createdAt`, `lastUsedAt`.                                                                                           |
| Enumeration / abuse                                                                                                   | Per-user limiters for start and unlink.                                                                                                                      |
| Open redirect after the callback                                                                                      | The redirect target is `FRONTEND_BASE_URL` (validated origin) plus a validated absolute path; the result is query-encoded.                                   |

## Decisions

- Start link is REST (`POST /api/social-identities/{provider}/link`): it must set the flow
  cookie, which a GraphQL resolver cannot do cleanly. It lives outside `/api/auth/social` so the
  firewall rule `^/api/` applies. List and unlink are GraphQL, as the issue proposes.
- Tombstone document instead of a soft-delete flag, so the unique `(user_id, provider)` index
  keeps its meaning and "delete" really deletes the identity.
- `User::hasPassword()` (default `true`; `false` for accounts created by `OAuthUserFactory`).
  Setting it back to `true` is left to #518; this issue does not touch password logic.
