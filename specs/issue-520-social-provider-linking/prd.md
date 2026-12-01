---
stepsCompleted: [requirements, traceability]
bmalphCommand: create-prd
project_name: 'VilnaCRM User Service'
issue: 520
date: '2026-11-28'
---

# PRD - Social provider linking (#520)

## Functional requirements

| Id    | Requirement                                                                                                                                                                                                                         | Issue AC                         |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- |
| FR-1  | `POST /api/social-identities/{provider}/link` (authenticated, recent sign-in and, when 2FA is on, a valid second-factor code) returns the provider authorization URL and sets the flow cookie; the OAuth state records the user id. | Link requires a signed-in user   |
| FR-2  | The OAuth callback of a link flow attaches the provider account to the recorded user whatever the provider e-mail, and redirects to the frontend with a result code.                                                                | Link a different e-mail          |
| FR-3  | After linking, signing in with that provider opens the same account and creates no second user.                                                                                                                                     | Link a different e-mail          |
| FR-4  | A provider account linked to another user, or a provider the user already has, is refused and nothing changes.                                                                                                                      | No double linking                |
| FR-5  | The callback of a link flow issues no access token, no refresh token and no cookie.                                                                                                                                                 | Link issues no tokens            |
| FR-6  | GraphQL `socialIdentities` returns exactly the caller's linked providers with `createdAt` and `lastUsedAt`, never the provider account id; unauthenticated callers are refused.                                                     | List is accurate and private     |
| FR-7  | GraphQL `unlinkSocialIdentityUser(input: {provider})` deletes the caller's identity.                                                                                                                                                | Unlink removes the link          |
| FR-8  | After an unlink, the next sign-in with that provider account does not re-attach it.                                                                                                                                                 | Unlink removes the link          |
| FR-9  | Unlinking the last way to sign in (no other identity, no known password) is refused with a stable message; with a password or another identity it succeeds.                                                                         | Last sign-in method is protected |
| FR-10 | Link and unlink emit domain events `oauth.social_identity_linked` and `oauth.social_identity_unlinked`, both carrying the session id.                                                                                               | Supporting work                  |
| FR-11 | A successful link and a successful unlink e-mail the account owner a notice (English and Ukrainian).                                                                                                                                | Owner is notified                |
| FR-12 | A link callback without `code` and with `error=access_denied` ends in the frontend redirect with `social_link=cancelled` and changes nothing; any other `error` is a provider failure.                                              | Consent refusal is a cancel      |
| FR-13 | Start and unlink check the recent sign-in, then the cheap guards, then the second factor, so a refused request never consumes a TOTP or recovery code.                                                                              | Step-up order                    |

## Non-functional requirements

- NFR-1 Security: state bound to user and browser (flow cookie); no user id from the request;
  sudo mode on start and unlink; no provider account id or token in any response or log.
- NFR-2 Rate limiting: per-user limiters `social_link_start` (REST) and `social_unlink`
  (GraphQL), env-configurable.
- NFR-3 Contracts: OpenAPI and GraphQL snapshots updated; stable error codes
  (`provider_account_already_linked`, `provider_already_linked`, `LAST_SIGN_IN_METHOD` in GraphQL, `social_identity_unlinked`).
- NFR-4 Quality: 100% line coverage, Infection MSI 100, Deptrac 0, PHPInsights thresholds.
- NFR-5 Compatibility: sign-in behaviour is unchanged except the explicit-unlink guard.

## Acceptance criteria to tests

See `features/social_identity_linking.feature` (Behat), the unit tests under
`tests/Unit/OAuth` and `tests/Integration/Auth/OAuthSocialLinkingIntegrationTest.php`.
