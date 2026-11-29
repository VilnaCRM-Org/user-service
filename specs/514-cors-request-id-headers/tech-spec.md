# Tech spec: allow X-Request-Id and X-Correlation-Id in CORS (issue #514)

Delivery scale: QUICK (one config line, no API contract change, 5 files).

## Problem

The CRM frontend sends `X-Request-Id` and `X-Correlation-Id` on every REST and GraphQL request.
Neither header is CORS-safelisted, so the browser sends a preflight listing both. NelmioCorsBundle
answers `400 Unauthorized header ...` for any requested header missing from `allow_headers`, so the
real request is never sent.

## Root cause

`config/packages/nelmio_cors.yaml` allows only `Content-Type` and `Authorization`.

## Decision

Maintainer decision (issue comment, 2026-11-27): interim fix in user-service until the API gateway
fronts it (VilnaCRM-Org/api-gateway-service#11). Remove the two headers at the gateway cut-over.

## Fix

Add both headers to `allow_headers`. `expose_headers` is unchanged: user-service does not echo
`X-Request-Id` and nothing in `src/` reads it. The issue's "optional" logging item is out of scope.

## Acceptance criteria to tests

| AC                                                                                      | Test                                                                                  |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `allow_headers` lists both headers                                                      | `CorsAllowOriginDefaultTest::testNelmioCorsAllowsCrmCorrelationRequestHeaders` (unit) |
| Preflight to `/api/graphql` requesting the four headers answers 200 and allows all four | `features/cors.feature` outline, `/api/graphql` row                                   |
| Same for `/api/users`                                                                   | `features/cors.feature` outline, `/api/users` row                                     |
| Unlisted headers are still rejected (no widening)                                       | `features/cors.feature` "still rejects an unlisted request header" (400)              |

## Impact list

- `config/packages/nelmio_cors.yaml`: config change.
- `features/cors.feature`, `tests/Behat/UserContext/SecurityHardeningContext.php`: new step with a requested-headers argument.
- `tests/Unit/Config/CorsAllowOriginDefaultTest.php`: config guard.
- `docs/advanced-configuration.md`: documents the allowed headers.
- No OpenAPI, GraphQL, `workspace.dsl`, migration, cache or load-test impact.

## Readiness self-check

- Issue open and reproduced from source: PASS
- ACs testable: PASS
- No contract or architecture change: PASS
- Verdict: PASS
