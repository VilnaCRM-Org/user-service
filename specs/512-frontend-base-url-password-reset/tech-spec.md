# Tech spec: password-reset link from a frontend base URL (#512)

Delivery scale: QUICK (bug fix, 1 new class, no API contract change, under 10 files).

## Problem

`PasswordResetEmailSentEventSubscriber` builds the reset link from `API_BASE_URL`, so the e-mail
points to the API host, which serves no `/password-reset` page. `API_BASE_URL` cannot be repointed:
it also builds the OAuth callback URIs.

## Root cause

`config/services.yaml` binds `$apiBaseUrl: '%env(API_BASE_URL)%'` to the subscriber.

## Fix

- New env var `FRONTEND_BASE_URL` (`.env`, `.env.test`, docs). Values per environment are in the
  issue comments (local `http://localhost:3000`, dev `https://app.dev.internal`, test
  `https://app.vilnacrmtest.com`, prod `https://app.vilnacrm.com`). `.env` ships it empty
  (fail-closed, the prod image bakes `.env`). Deployment: set it in the Kubernetes Deployment/ConfigMap
  of both web and messenger-worker pods; a bad value breaks all domain-event handling.
- New `App\Shared\Application\Factory\FrontendUrlFactory` (existing `Factory/` directory):
  validates the origin in its constructor (absolute http(s), no path, no query, fragment or credentials, non-empty), builds
  `<origin><path>?<urlencoded query>`. Reusable by #528 (`/confirm-email?token=...`).
- `services.yaml` binds `$frontendBaseUrl: '%env(FRONTEND_BASE_URL)%'` to the factory.
  Unset variable: Symfony `EnvNotFoundException`. Empty or invalid value: `InvalidArgumentException`.
  Both fail when the factory is built, not by emitting a relative or API-host link.
- Subscriber takes the factory instead of `$apiBaseUrl`; path and `urlencode` semantics unchanged.

## AC to test mapping

| AC                                                  | Test                                                                                                                                                                                               |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Env var in `.env`, `.env.test`, documented          | `FrontendBaseUrlWiringTest::testCommittedEnvShipsEmptyFailClosedDefault` (`.env`), `testEnvFileDefinesAValidFrontendOrigin` (dev, test, load_test, schemathesis), `docs/advanced-configuration.md` |
| Bound to the factory, not `API_BASE_URL`            | `FrontendBaseUrlWiringTest::testFactoryIsBoundToFrontendBaseUrlOnly`                                                                                                                               |
| Path `/password-reset?token=<urlencoded>` unchanged | `PasswordResetEmailSentEventSubscriberTest`, `FrontendUrlFactoryTest::testCreateAppendsPathAndEncodedQuery`                                                                                        |
| Missing or empty setting fails wiring               | `FrontendUrlFactoryTest::testInvalidBaseUrlFailsWiring` (empty, blank, relative, path, ...); unset var: Symfony env processor                                                                      |
| Subscriber test asserts host from frontend setting  | `PasswordResetEmailSentEventSubscriberTest` (uses a frontend URL distinct from any API URL)                                                                                                        |

Behat and e-mail fixtures: no step reads the host of the reset link (only the token via
`PasswordResetTokenRecorder`), so none change.

## Impact list

`.env`, `.env.dev`, `.env.test`, `.env.load_test`, `.env.schemathesis`, `config/services.yaml`, `docs/advanced-configuration.md`,
`docs/getting-started.md`, subscriber, factory, 4 tests (incl. `FrontendBaseUrlWiringTest`). No OpenAPI/GraphQL/workspace.dsl change.
Out of scope: `CORS_ALLOW_ORIGIN`. This repo has no Kubernetes manifests; deployment values are tracked in user-service-infrastructure#82.

## Readiness self-check

- Issue open, AC testable: PASS. Layering: Application factory, no Domain change: PASS.
- No new directory, no quality config touched: PASS. Verdict: PASS.
