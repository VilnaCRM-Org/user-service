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
  -> StartSocialLinkCommandHandler: step-up (recent sign-in), provider supported, user lacks provider, then 2FA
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
- `users.hasPassword` (nullable boolean; a document without the field hydrates as null and
  `hasPassword()` reads it as `true`).
  > The unlink guard does not trust that default: it uses `User::isPasswordKnown()`, which is
  > true only for an explicit `true`. An account that is not backfilled yet (null) is treated as
  > having no known password, so unlink can never lock it out: it needs another linked
  > identity, or the owner sets a password first. The #547 backfill
  > (`BackfillSocialAccountsHasPasswordCommand`) sets `false` for social-created accounts.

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
  missing session (`link_session_ended`). The link is keyed by provider account id alone:
  `OAuthProviderInterface::fetchProviderId` fetches only the resource owner id, so an account
  without an e-mail (Facebook, X) or without a verified e-mail (GitHub, Google) links like any
  other and the link flow never answers `provider_email_unavailable` or
  `unverified_provider_email` (the sign-in flow still does).
- Concurrency: duplicate-key errors of `social_identities` map to the already-linked refusals,
  the tombstone save is idempotent, the identity removal and the tombstone are one flush
  (record first), and the last-sign-in guard is re-checked after the removal, which puts the
  identity back when the user would be left without a way to sign in or the recount fails.
- Step-up order for start and unlink: recent sign-in, then the cheap guards (provider
  supported and not linked, unlink guards), then the second factor, so a refused request never
  consumes a TOTP or recovery code.
- A successful link e-mails the owner (`SocialIdentityLinkedNotificationSubscriber`).
