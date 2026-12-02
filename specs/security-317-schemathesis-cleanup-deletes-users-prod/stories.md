# Stories — Security #317

## Story 1 — Confine the Schemathesis cleanup listener to the schemathesis environment (FR-1)

**Change**

- `config/services.yaml`: remove the `SchemathesisCleanupListener` service+`kernel.terminate`
  registration from the base file, and add the class to the `App\:` autowiring `exclude` list so
  it is never auto-defined in `dev`/`test`/`load_test`/`prod`.
- `config/services_schemathesis.yaml`: declare the listener here (loaded only in the
  `schemathesis` env by `MicroKernelTrait`) with `autowire: true`, `$cache: '@cache.user'`,
  `$appEnv: '%kernel.environment%'` and the `kernel.event_listener` tag for `kernel.terminate`.
- The cleanup behavior (user-deleted events and cache tag invalidation) is kept as on main.

**Test mapping**

- Positive: in the `schemathesis` env the listener is wired and deletes — covered by
  `SchemathesisCleanupListenerEnvironmentGuardTest::testListenerDeletesWhenEnvironmentIsSchemathesis`
  and the existing `SchemathesisCleanupListenerCleanupTest` suite (built with the default
  `schemathesis` env).
- Negative: the container must not define the listener outside `schemathesis`, and the
  `event_dispatcher` must hold no `kernel.terminate` listener of that class — covered by the
  integration test `SchemathesisCleanupListenerRegistrationTest`.
- Edge: load_test env (which also relaxes rate limiting) must not pick up the listener — covered
  by the `load_test` data-provider case in the guard test.

**Verify**

```bash
make unit-tests
make integration-tests
make psalm
make deptrac
make phpinsights
```

## Story 2 — Hard runtime environment guard in the listener (FR-2, FR-3)

**Change**

- `src/User/Infrastructure/EventListener/SchemathesisCleanupListener.php`: add
  `public const ENVIRONMENT = 'schemathesis'` and a `private readonly string $appEnv`
  constructor argument (last parameter). `__invoke` returns early when
  `$this->appEnv !== self::ENVIRONMENT`, before any matcher/extractor/repository work.

**Test mapping**

- Positive: deletion still happens when `appEnv === 'schemathesis'` —
  `testListenerDeletesWhenEnvironmentIsSchemathesis`.
- Negative: a fully matching malicious batch request (cleanup header, 201, `/api/users/batch`,
  victim emails) triggers ZERO repository/delete/event/cache calls when `appEnv` is
  `prod`/`dev`/`test`/`load_test` — `testListenerNeverDeletesOutsideSchemathesisEnvironment`
  (data provider). This FAILS without the guard and PASSES with it.
- Edge: existing matcher skip cases (missing header, non-2xx status, unhandled path, malformed
  payload) remain green in the `schemathesis` env — existing
  `SchemathesisCleanupListenerHeaderStatusSkipTest` / `...PayloadSkipTest`.

**Verify**

```bash
make unit-tests
make integration-tests
make psalm
make deptrac
make phpinsights
```
