# Tech spec: GraphQL auth mutations bypass rate limiting (#550)

Delivery scale: QUICK (security bug fix, 1 source file, no API contract change).

## Problem

`ApiRateLimitGraphQlResolver::resolveMutationTargets()` matched `signIn`, `refreshToken`,
`completeTwoFactor`, `confirmPasswordReset`, `signOut` and `signOutAll`. API Platform
suffixes GraphQL fields with the resource name, so the real fields are `signInUser`,
`refreshTokenUser`, `completeTwoFactorUser`, `confirmPasswordResetUser`, `signOutUser` and
`signOutAllUser` (`.github/graphql-spec/spec`). Every arm fell through to `default => []`.

## Root cause

Hard-coded names that were never checked against the schema; the unit tests reused the
same wrong names, so they passed.

## Fix

- Six public constants plus `THROTTLED_MUTATIONS` on the resolver; the `match` uses the constants.
- Input shape verified per mutation: all read `variables.input` or `variables` (unchanged):
  `email` (signInUser), `pendingSessionId` (completeTwoFactorUser); refreshTokenUser,
  confirmPasswordResetUser, signOutUser and signOutAllUser need no input (IP / JWT subject keys).
- No change to limits or quality configs.

## AC to test mapping

| AC | Test |
| --- | --- |
| Six mutations rate limited like REST | Unit: `ApiRateLimitGraphQlResolverTest`, `...EdgeCasesTest`, `ApiRateLimitRequestResolverLimitersTest` (real names). Behat: `features/rate_limiting.feature` GraphQL scenarios for all six. |
| Every match name exists in schema, enforced | Unit: `ApiRateLimitGraphQlResolverSchemaTest` parses `.github/graphql-spec/spec`. |

## Impact

`src/Shared/Application/Resolver/RateLimit/ApiRateLimitGraphQlResolver.php`, unit tests, Behat
feature and GraphQL auth context (new `confirmPasswordReset` step). PRs #547 and #551 add arms
to the same `match`; expect a small textual conflict, keep all arms.

## Known limitation (follow-up)

The resolver reads input only from `variables`; inline literal arguments
(`signInUser(input: {email: "x"})`) are not parsed, so the per-email and per-2FA-user limiters
are skipped for inline literals (IP limiters still apply). Out of scope for #550.

## Readiness self-check

- AC testable: yes. No contract, schema or architecture change. Coverage: new constants are
  covered by existing arms; schema test adds no uncovered src lines. MSI: arm names are
  asserted by per-mutation tests.
