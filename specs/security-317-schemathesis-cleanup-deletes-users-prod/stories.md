# Stories — Security #317

## Story 1 — Confine the Schemathesis cleanup listener to the schemathesis environment (FR-1)

**Change**

- `config/services.yaml`: remove the `SchemathesisCleanupListener` service+`kernel.terminate`
  registration from the base file, and add the class to the `App\:` autowiring `exclude` list so
  it is never auto-defined in `dev`/`test`/`load_test`/`prod`.
- `config/services_schemathesis.yaml`: declare the listener here (loaded only in the
  `schemathesis` env by `MicroKernelTrait`) with `autowire: true`, `$cache: '@cache.user'`,
  and the `kernel.event_listener` tag for `kernel.terminate`.
- The cleanup behavior (user-deleted events and cache tag invalidation) is kept as on main.

**Test mapping**

- Positive: with `appEnv = schemathesis` the listener deletes — covered by the existing
  `SchemathesisCleanupListenerCleanupTest` cases, which construct the listener directly. No
  test asserts its wiring in the `schemathesis` container: the Schemathesis CI job
  (`make schemathesis-validate`) sends the cleanup header but does not check that cleanup ran.
- Negative: the container must not define the listener outside `schemathesis`, and the
  `event_dispatcher` must hold no `kernel.terminate` listener of that class — covered by the
  integration test `SchemathesisCleanupListenerRegistrationTest`.
- Edge: the `load_test` env (which also relaxes rate limiting) has no `services_load_test.yaml`
  entry for the listener, so it is never registered there; the `load_test` data-provider case in
  the guard test covers the runtime guard only (no cleanup side effects), not container
  registration.

**Verify**

```bash
make unit-tests
make integration-tests
make psalm
make deptrac
make phpinsights
```

## Story 2 — Hard runtime environment guard in the cleanup matcher (FR-2, FR-3)

**Change**

- `src/User/Infrastructure/Resolver/SchemathesisCleanupResolver.php`: add
  `public const ENVIRONMENT = 'schemathesis'` and a `private readonly string $appEnv`
  constructor argument (`$appEnv: '%kernel.environment%'` in `config/services.yaml`).
  `matches()` is false unless `$this->appEnv === self::ENVIRONMENT`, so the listener returns
  before any extractor/repository work. The listener itself is unchanged from main.

**Test mapping**

- Positive: deletion still happens when `appEnv === 'schemathesis'` —
  the existing `SchemathesisCleanupListenerCleanupTest` cases.
- Negative: a fully matching malicious batch request (cleanup header, 201, `/api/users/batch`,
  victim emails) triggers ZERO repository/delete/event/cache calls when `appEnv` is
  `prod`/`dev`/`test`/`load_test` — `testListenerDoesNothingOutsideSchemathesisEnvironment`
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
