---
stepsCompleted: [context, layers, security, contracts]
bmalphCommand: create-architecture
project_name: 'VilnaCRM User Service'
issue: 520
date: '2026-11-28'
---

# Architecture notes - Social provider linking (#520)

## Flow

```text
signed-in client --POST /api/social-identities/{p}/link (Bearer)--> SocialLinkStartController
  -> StartSocialLinkCommandHandler: step-up (recent sign-in + 2FA), provider supported, user lacks provider
  -> InitiateOAuthCommand(linkUserId)  -> OAuthStatePayload(linkUserId) in Redis
  <- 200 {authorization_url} + Set-Cookie oauth_flow_binding
browser --provider--> GET /api/auth/social/{p}/callback (flow cookie, no Bearer)
  -> HandleOAuthCallbackCommandHandler: validateAndConsume(state, provider, cookie)
       linkUserId === null -> existing sign-in
       linkUserId !== null -> OAuthLinkCallbackHandler -> SocialIdentityLinker::linkToUser
  <- 302 FRONTEND_BASE_URL + OAUTH_SOCIAL_LINK_REDIRECT_PATH ?social_link=<result>&provider=<p>
```

## Layers (Deptrac-clean)

- Domain: `OAuthStatePayload.linkUserId`; `UnlinkedSocialIdentity` entity and repository
  interface; `SocialIdentityRepositoryInterface::findByUserId/delete`; `SocialIdentityException`
  family with `getErrorCode()` and translation keys; `SocialIdentityLinkedEvent` and
  `SocialIdentityUnlinkedEvent`; `User::hasPassword()`.
- Application: `StartSocialLinkCommand(+Handler)`, `UnlinkSocialIdentityCommand(+Handler)`,
  `OAuthLinkCallbackHandler`, `SocialIdentityLinker` (sign-in link with tombstone guard,
  `linkToUser`), `SocialIdentityUnlinker`, `SocialLinkRedirectUrlFactory`,
  `SocialIdentityCollectionProvider`, `UnlinkSocialIdentityMutationResolver`,
  `SocialLinkStartController`, `StepUpAuthenticationValidator` (User context, from #547).
- Infrastructure: Mongo repositories, `OAuthPublisher` methods, log subscriber entries.
- Shared: `SocialLinkStartEndpointFactory` (OpenAPI), rate-limit resolvers, limiter config.

## Data

- `social_identity_unlinks(id, provider, provider_id, user_id, unlinked_at)`, unique index
  `(user_id, provider, provider_id)`.
- `users.hasPassword` (boolean; documents without the field read as `true`).
  > Assumption: existing social-created users cannot be told apart from password users, so
  > they read `true`; an operator backfill of `hasPassword=false` for users whose only
  > credential is a social identity is recommended before enabling unlink for them.

## Interplay

- #518 owns exposing `hasPassword` and flipping it to `true` when a social-only account sets a
  password. Until then a social-only account that resets its password keeps
  `hasPassword=false`, which only makes the last-method rule stricter (safe side).
- #512 provides `FrontendUrlFactory` and `FRONTEND_BASE_URL`; this branch merges that branch.
- #468 (sign-in auto-link hardening) is untouched except the explicit-unlink guard.

## Review follow-up (PR #551)

- Depends on #547: `User::hasPassword`, `markPasswordAsUnknown()`, the backfill command and
  `StepUpAuthenticationValidator` come from there; `SudoModeValidator` was removed.
- Start and unlink require a recent sign-in and the second factor when 2FA is on.
- The link state records the starting session id; the callback refuses a revoked, expired or
  missing session (`link_session_ended`) and an unverified provider e-mail.
- Concurrency: duplicate-key errors of `social_identities` map to the already-linked refusals,
  the tombstone save is idempotent, and the last-sign-in guard is re-checked after the delete.
- A successful link e-mails the owner (`SocialIdentityLinkedNotificationSubscriber`).
