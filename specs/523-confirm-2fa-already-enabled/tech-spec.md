# Tech spec: confirmTwoFactorUser must refuse when 2FA is already enabled (#523)

Delivery scale: QUICK (one-handler bug fix, <= 5 source files). Both OpenAPI files document the
409 for confirm and setup.

## Problem

`confirmTwoFactorUser` (GraphQL) and `POST /api/2fa/confirm` (REST) share
`ConfirmTwoFactorCommandHandler`. It only requires a stored secret, which stays stored while 2FA is
enabled. A second confirm with a current TOTP code succeeds, calls `enableTwoFactor()` again, appends
8 more recovery codes (old ones stay valid) and revokes other sessions again. It also bypasses the
300 s re-authentication window of `regenerateRecoveryCodesUser`.

## Root cause

No `isTwoFactorEnabled()` guard in `resolveUser()`, unlike `SetupTwoFactorCommandHandler`.

## Fix

New `AuthenticatedUserResolver::resolveWithPendingTwoFactorSetup()` (handler delegates to it; this also
keeps the handler under the PHPMD coupling limit) resolves the user, then before the secret check throws `ConflictHttpException('Two-factor authentication is already enabled.')` (409),
identical to setup. The guard runs before TOTP verification, so no side effects occur
(no save, no recovery codes, no session revocation, no events). Both REST and GraphQL go through the
same handler and the same exception mapping as setup.

> Assumption: refusing (409) is chosen over delete-old-codes-and-reauth, as the issue lists it first and
> it needs no new re-auth logic. Recovery codes are regenerated via the dedicated endpoint.

## AC -> test mapping

| AC                                                              | Test                                                                                                                  |
| --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Confirm on enabled account refused with 409 and setup's message | Unit `testAlreadyEnabledThrowsConflictWithoutSideEffects`; Behat "2FA confirm when 2FA is already enabled is refused" |
| No extra recovery codes / session revocation / events           | Unit `expectNoConfirmSideEffects` in the same test                                                                    |
| Enabled check wins even without a stored secret                 | Unit resolver `testPendingSetupThrowsConflictWhenEnabledWithoutStoredSecret`                                          |
| Regression: second confirm after a successful confirm           | Behat "Second 2FA confirm after a successful confirm is refused"                                                      |
| GraphQL entry point                                             | Behat "Confirm 2FA mutation is refused when 2FA is already enabled" in `features/graphql_authentication.feature`      |

## Impact list

- `src/User/Application/CommandHandler/ConfirmTwoFactorCommandHandler.php`, `src/User/Application/Resolver/AuthenticatedUserResolver.php`
- tests: unit handler test, `AuthenticatedUserResolverTest`, `features/two_factor_auth.feature`,
  `features/graphql_authentication.feature`
- Unchanged: GraphQL snapshot, workspace.dsl, load tests (confirm load script runs on fresh setup).

## Readiness self-check: PASS

- Issue open and reproducible; AC testable; both OpenAPI files document the 409 for confirm and
  setup; no new directories/classes; Domain untouched.
