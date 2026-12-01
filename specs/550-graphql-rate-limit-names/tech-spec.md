# Tech spec: GraphQL auth mutations bypass rate limiting (#550)

Delivery scale: QUICK (security bug fix touching the rate-limit listener flow, service wiring, new resolver classes, tests and Behat; no API contract change).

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

- Eleven public constants plus `THROTTLED_MUTATIONS` on the resolver (`signInUser`,
  `refreshTokenUser`, `completeTwoFactorUser`, `confirmPasswordResetUser`, `signOutUser`,
  `signOutAllUser`, `updateUser`, `setPasswordUser`, `confirmEmailChangeUser`,
  `cancelEmailChangeUser`, `removeAvatarUser`); the `match` uses only the constants and a unit
  test keeps the list equal to the schema.
- Alternative transports and inline arguments are in scope (found in review): a regex over the
  raw query and `variables.input` let aliases, comments, fragments, inline arguments,
  `application/graphql` bodies, URL query parameters and GET requests slip through.
  `GraphQlMutationInvocationExtractor` now rebuilds what API Platform executes
  (`GraphQlRequestParameterResolver` mirrors `EntrypointAction::parseRequest`), parses the
  query with the webonyx parser injected as a closure (see Design: no static access, syntax
  error: no targets), selects the
  operation the executor runs (the one named by `operationName`, or the only one when the
  document holds a single operation; several operations without a name are rejected by GraphQL,
  so no targets), walks root fields through inline fragments and named
  fragment spreads (each fragment once), merges fields sharing a response name (alias or field name) into one, like the executor, and
  emits one `(field, input)` pair per remaining occurrence; the result is memoised on the
  request so both phases parse the body once. `input` comes from the AST (inline literals, variables, variable defaults,
  nesting), so each `signInUser` call consumes its own per-email limiter.
- The old `completeTwoFactor` substring match in `ApiRateLimitAuthTargetResolver` was removed;
  the GraphQL resolver is the single source (it also matched `completeTwoFactorUser`, which
  consumed the 2FA limiters twice per request).
- GraphQL targets resolve in two phases: `ApiRateLimitGraphQlResolver::resolve()` returns every
  target that needs no read (one `twofa_verification_ip` per `completeTwoFactorUser`
  occurrence) and `resolveDeferred()` returns the `twofa_verification_user` targets. The
  listener consumes the first phase and runs the second (the pending-session reads) only after
  all of it was accepted, so reads per admitted request never exceed the IP tokens it consumed.
- No change to limits or quality configs.

## Design: where the parse happens

Evaluated: decorating `ApiPlatform\GraphQl\ExecutorInterface` and passing a graphql-php
validation rule, so graphql-php parses and API Platform has already decoded the transport.
Rejected because `EntrypointAction` catches every `\Exception` from the executor and always
returns `new JsonResponse(...)` (HTTP 200 with a GraphQL `errors` array); a validation error
is rendered the same way. The executor path therefore cannot produce the 429 with
`application/problem+json` and `Retry-After` that `ApiRateLimitListener` returns for REST, and
it would also move the global limiter after the endpoint limiters. Contract constraint wins.

Chosen: keep the `kernel.request` listener (identical 429 body, headers, limiter names, keys,
single consumption, before any resolver runs) and remove only the static call. The webonyx
parser is public solely as `Parser::parse()` (the instance `parseDocument()` is private), and
phpmd-strict forbids static access in `src`. The extractor now receives the parser as a
`Closure $documentParser`, wired in `config/services.yaml` as the `app.graphql.document_parser`
service (`from_callable`). No suppression, no config of the quality tools touched; the
transport rebuilding stays because the request is needed before the executor runs.
Other library static calls in the rate-limit directory: none.

## AC to test mapping

| AC                                                                                                                    | Test                                                                                                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Six mutations rate limited like REST                                                                                  | Unit: `ApiRateLimitGraphQlResolverTest`, `...EdgeCasesTest`, `ApiRateLimitRequestResolverLimitersTest` (real names). Behat: `features/rate_limiting.feature` GraphQL scenarios for all six. |
| Every match name exists in schema, enforced                                                                           | Unit: `ApiRateLimitGraphQlResolverSchemaTest` parses `.github/graphql-spec/spec` and resolves a request per throttled constant to non-empty targets.                                        |
| Inline arguments, aliases, fragments, comments, `application/graphql`, URL query, GET, `operationName`, syntax errors | Unit: `GraphQlMutationInvocationExtractor*Test`, `ApiRateLimitGraphQlResolverTransportTest`. Behat: per-email limit with inline arguments and with an `application/graphql` body.           |
| 2FA limiters consumed once per request                                                                                | Unit: `ApiRateLimitRequestResolverLimitersTest::testCompleteTwoFactorUserMutationConsumesEachLimiterExactlyOnce`.                                                                           |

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
