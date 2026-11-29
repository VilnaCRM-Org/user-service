# Tech spec: GraphQL auth mutations bypass rate limiting (#550)

Delivery scale: QUICK (security bug fix inside the rate-limit resolver directory, no API contract change).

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

- Six public constants plus `THROTTLED_MUTATIONS` on the resolver; the `match` uses only the
  constants. When #547 and #551 merge, their arms (`updateUser`, `setPasswordUser`,
  `confirmEmailChangeUser`, `cancelEmailChangeUser`, `unlinkSocialIdentityUser`) must become
  constants listed in `THROTTLED_MUTATIONS` too.
- Alternative transports and inline arguments are in scope (found in review): a regex over the
  raw query and `variables.input` let aliases, comments, fragments, inline arguments,
  `application/graphql` bodies, URL query parameters and GET requests slip through.
  `GraphQlMutationInvocationExtractor` now rebuilds what API Platform executes
  (`GraphQlRequestParameterResolver` mirrors `EntrypointAction::parseRequest`), parses the
  query with webonyx `Parser::parse` (syntax error: no targets), selects the mutation
  operations (`operationName` or all), walks root fields through inline fragments and named
  fragment spreads (each fragment once), ignores aliases and emits one `(field, input)` pair
  per occurrence. `input` comes from the AST (inline literals, variables, variable defaults,
  nesting), so each `signInUser` call consumes its own per-email limiter.
- The old `completeTwoFactor` substring match in `ApiRateLimitAuthTargetResolver` was removed;
  the GraphQL resolver is the single source (it also matched `completeTwoFactorUser`, which
  consumed the 2FA limiters twice per request).
- No change to limits or quality configs.

## AC to test mapping

| AC | Test |
| --- | --- |
| Six mutations rate limited like REST | Unit: `ApiRateLimitGraphQlResolverTest`, `...EdgeCasesTest`, `ApiRateLimitRequestResolverLimitersTest` (real names). Behat: `features/rate_limiting.feature` GraphQL scenarios for all six. |
| Every match name exists in schema, enforced | Unit: `ApiRateLimitGraphQlResolverSchemaTest` parses `.github/graphql-spec/spec` and resolves a request per throttled constant to non-empty targets. |
| Inline arguments, aliases, fragments, comments, `application/graphql`, URL query, GET, `operationName`, syntax errors | Unit: `GraphQlMutationInvocationExtractor*Test`, `ApiRateLimitGraphQlResolverTransportTest`. Behat: per-email limit with inline arguments and with an `application/graphql` body. |
| 2FA limiters consumed once per request | Unit: `ApiRateLimitRequestResolverLimitersTest::testCompleteTwoFactorUserMutationConsumesEachLimiterExactlyOnce`. |

## Impact

`src/Shared/Application/Resolver/RateLimit/` (`ApiRateLimitGraphQlResolver`,
`ApiRateLimitAuthTargetResolver`, four new `GraphQl*` resolver classes), unit tests, Behat
feature and GraphQL contexts. `GraphQL\` is already an allowed Application dependency (Deptrac
0 violations). PRs #547 and #551 add arms to the same `match`; expect a small textual
conflict, keep all arms.

## Readiness self-check

- AC testable: yes. No contract, schema or architecture change. Coverage: new constants are
  covered by existing arms; schema test adds no uncovered src lines. MSI: arm names are
  asserted by per-mutation tests.
