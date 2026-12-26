# Load testing

The load-test kit is in `tests/Load`. It runs [K6](https://k6.io) from the pinned image `grafana/k6` (nothing is built) against the production image of the service. This document describes the profiles, the budgets and the rule that derives them, how to add a scenario, and the isolated environment the runs use. Runs happen locally or in the GitHub workflow; no cloud runner is part of the service.

## Profiles

Each scenario runs up to four profiles. The settings of every profile are declared per endpoint in `tests/Load/config.json.dist`.

| Profile | Shape | Requests per second | Virtual users | Duration | Where it runs |
| --- | --- | --- | --- | --- | --- |
| `smoke` | constant arrival rate | 10 | 5 | 10 seconds | every pull request and every push to `main` (`make smoke-load-tests`) |
| `average` | ramp up, plateau, ramp down | peak 25 | 25 | 3 seconds rise, 10 seconds plateau, 3 seconds fall | on demand (`make average-load-tests`) |
| `stress` | ramp up, plateau, ramp down | peak 150 | 150 | 3 seconds rise, 10 seconds plateau, 3 seconds fall | on demand (`make stress-load-tests`) |
| `spike` | ramp up, ramp down | peak 200 | 200 | 5 seconds rise, 5 seconds fall | on demand (`make spike-load-tests`) |

`make load-tests` runs all four profiles one after the other, with the pause `delayBetweenScenarios` (60 seconds) between them. Only the smoke profile runs in a pipeline. The smoke profile of the one shipped scenario takes about 15 seconds once the environment is up.

A run fails when the p99 of the request duration of a profile exceeds its budget, or when the success rate of its checks is not above 99%. The runners fail with `Error: No load test scenarios found.` when `tests/Load/scripts` holds no scenario.

## Budgets

`threshold` in `tests/Load/config.json.dist` is the p99 budget in milliseconds. It must be a positive number; any other value is rejected with `Invalid threshold value` before the run starts. A local `tests/Load/config.json` (git-ignored) overrides the file, and the variables `API_HOST` and `API_PORT` override the target.

The budgets of the `health` scenario (`GET /api/health`, checked for status 204):

| Profile | Budget (p99, milliseconds) | Ceiling (milliseconds) | Where the budget comes from |
| --- | --- | --- | --- |
| `smoke` | 50 | 500 | the budget rule applied to the p99 measured on a 4-vCPU GitHub-hosted runner (7.25 ms on 2026-11-11) |
| `average` | 200 | 200 | the ceiling: no hosted-runner measurement |
| `stress` | 1000 | 1000 | the ceiling: no hosted-runner measurement |
| `spike` | 5000 | 5000 | the ceiling: no hosted-runner measurement |

Each health request, at the time of this measurement, made one `SELECT 1` and one call to the queue service of the template; the service now probes PostgreSQL and Valkey and reads the key files. The smoke profile ran on a 4-vCPU GitHub-hosted runner in the job `Smoke load tests` of commit `db7fe08` (2026-11-11): p99 7.25 ms, 101 of 101 checks passed. The rule gives 3 x 7.25 = 21.75 ms, rounded up to 30 ms, raised to the floor of 50 ms, so the smoke budget is 50 ms. A second hosted run, job `Smoke load tests` of commit `14d0d18` on the same day, measured a p99 of 6.45 ms with 101 of 101 checks: the rule gives 3 x 6.45 = 19.35 ms, rounded up to 20 ms, raised to the floor of 50 ms, so the budget stays 50 ms. CI runs the smoke profile only. The average, stress and spike profiles run in no pipeline (each of them, and `make load-tests`, was run locally on 2026-11-11; see the table below), so they have no hosted-runner measurement and stay at their ceilings; their local measurements are in the table below and are not hosted-runner values. On that machine, while other work shared it, a second stress run measured 1.48 s and failed the 1000 ms budget (load average 9.3), and one smoke run during a concurrent container compile measured 66.41 ms and failed the 50 ms budget (load average 11); every other local run stayed within its budget. The budgets and ceilings were not changed: the rule uses the hosted-runner value, and a busy developer machine can fail `make smoke-load-tests`.

The four budget values are protected configuration: changing one needs the label `approved-config-change` on the pull request. The rest of the file changes freely. The success-rate threshold of the checks (above 99%) lives in `tests/Load/utils/thresholdsBuilder.js`, which is a protected file in its entirety.

### The budget rule

Each budget is three times the p99 measured on a 4-vCPU GitHub-hosted runner, rounded up to a multiple of 10 milliseconds, and it is not below 50 milliseconds (so that runner noise does not fail the gate) and not above its ceiling:

```text
budget = min(ceiling, max(50, 3 x measured p99 rounded up to 10))
```

Ceilings: smoke 500 ms, average 200 ms, stress 1000 ms, spike 5000 ms (the PHP template used 9000 ms for smoke).

Procedure:

1. After the first run of the smoke profile on a hosted runner, read the p99 of the `smoke` profile from the job log or from the `load-test-results-<shard>` artifact.
2. Compute the budget with the rule and record the measurement, its date and the budget in the table below.
3. Change `threshold` of the smoke profile in `tests/Load/config.json.dist` in a pull request with the label `approved-config-change`.
4. The average, stress and spike profiles run in no pipeline. They stay at their ceilings until a maintainer measures them on comparable hardware and applies the same rule.

## Measured values

One row per measurement. Add a row for every new measurement; do not overwrite old rows. Only a hosted-runner row derives a budget; a local row records what the profile measured on that machine. An empty cell means that nothing has been measured yet.

| Scenario | Profile | Environment | Date | Measured p99 (ms) | Budget derived (ms) | Budget in `config.json.dist` (ms) |
| --- | --- | --- | --- | --- | --- | --- |
| `health` | `smoke` | local, 4 vCPU virtual machine, inside `make ci` after a clean clone, production image, `BUILD_IMAGE=0` (details in `docs/operations.md`) | 2026-11-11 | 14.79 | not derived; the rule uses the hosted-runner value | 500 |
| `health` | `smoke` | GitHub-hosted runner, 4 vCPU, `ubuntu-24.04`, job `Smoke load tests` of commit `db7fe08`, production image | 2026-11-11 | 7.25 | 50 (3 x 7.25 = 21.75, rounded up to 30, floor 50) | 50 |
| `health` | `smoke` | GitHub-hosted runner `ubuntu-24.04`, job `Smoke load tests` (job id 130769689140, run 43091554513) of commit `14d0d18`, production image built in the job; that commit still held the budget of 500 ms (101 of 101 checks) | 2026-11-11 | 6.45 | 50 (3 x 6.45 = 19.35, rounded up to 20, floor 50) | 50 |
| `health` | `average` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make average-load-tests` (324 requests, checks 100%) | 2026-11-11 | 14.34 | not derived; the rule uses the hosted-runner value | 200 |
| `health` | `stress` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make stress-load-tests` (1949 requests, checks 100%) | 2026-11-11 | 16.71 | not derived; the rule uses the hosted-runner value | 1000 |
| `health` | `spike` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make spike-load-tests` (999 requests, checks 100%) | 2026-11-11 | 219.98 | not derived; the rule uses the hosted-runner value | 5000 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` (all four profiles in one run, 3374 checks, 100%) | 2026-11-11 | 25.37 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `average` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` | 2026-11-11 | 19.13 | not derived; the rule uses the hosted-runner value | 200 |
| `health` | `stress` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` | 2026-11-11 | 57.23 | not derived; the rule uses the hosted-runner value | 1000 |
| `health` | `spike` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` | 2026-11-11 | 91.77 | not derived; the rule uses the hosted-runner value | 5000 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make smoke-load-tests`, three runs on an idle machine (101 checks each, 100%) | 2026-11-11 | 25.88, 23.51, 35.22 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make smoke-load-tests`, three runs with all four cores busy (load average 9 to 12; 101 checks each, 100%) | 2026-11-11 | 24.51, 23.71, 30.43 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make smoke-load-tests`, three runs as the machine was (100 checks each, 100%) | 2026-11-11 | 18.9, 22.55, 16.66 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make smoke-load-tests`, three runs with four busy loops (100 checks each, 100%) | 2026-11-11 | 33.63, 20.03, 17.66 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make smoke-load-tests` during a concurrent container compile (load average 11; 100 of 100 checks); **crossed the budget, exit 2** | 2026-11-11 | 66.41 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `average` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make average-load-tests` (325 of 325 checks) | 2026-11-11 | 32.04 | not derived; the rule uses the hosted-runner value | 200 |
| `health` | `stress` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make stress-load-tests` (load average 9.3; 1873 of 1873 checks, 76 dropped iterations); **crossed the budget, exit 2** | 2026-11-11 | 1480 | not derived; the rule uses the hosted-runner value | 1000 |
| `health` | `spike` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make spike-load-tests` (999 of 999 checks) | 2026-11-11 | 144.85 | not derived; the rule uses the hosted-runner value | 5000 |
| `health` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make load-tests` (all four profiles in one run, 3374 of 3374 checks) | 2026-11-11 | 38.86 | not derived; the rule uses the hosted-runner value | 50 |
| `health` | `average` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make load-tests` | 2026-11-11 | 35.63 | not derived; the rule uses the hosted-runner value | 200 |
| `health` | `stress` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make load-tests` | 2026-11-11 | 399.22 | not derived; the rule uses the hosted-runner value | 1000 |
| `health` | `spike` | local, 4 vCPU and 15 GB Linux virtual machine shared with other work, production image, `BUILD_IMAGE=0`, `make load-tests` | 2026-11-11 | 394.73 | not derived; the rule uses the hosted-runner value | 5000 |
| `createUserBatch` | `smoke` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` (all four profiles in one run, 544 of 544 checks, 0 failed requests) | 2026-12-20 | 872 | not derived; the rule uses the hosted-runner value | 6000 |
| `createUserBatch` | `average` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` (all four profiles in one run, 544 of 544 checks, 0 failed requests) | 2026-12-20 | 407 | not derived; the rule uses the hosted-runner value | 10000 |
| `createUserBatch` | `stress` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` (all four profiles in one run, 544 of 544 checks, 0 failed requests) | 2026-12-20 | 1510 | not derived; the rule uses the hosted-runner value | 50000 |
| `createUserBatch` | `spike` | local, 4 vCPU and 15 GB Linux virtual machine, production image, `BUILD_IMAGE=0`, `make load-tests` (all four profiles in one run, 544 of 544 checks, 0 failed requests) | 2026-12-20 | 1950 | not derived; the rule uses the hosted-runner value | 60000 |

## Running the tests

| Target | What it does |
| --- | --- |
| `make smoke-load-tests` | every scenario, smoke profile |
| `make average-load-tests` | every scenario, average profile |
| `make stress-load-tests` | every scenario, stress profile |
| `make spike-load-tests` | every scenario, spike profile |
| `make load-tests` | every scenario, all four profiles |
| `make execute-load-tests-script scenario=health runAverage=false runStress=false runSpike=false` | one scenario; every profile runs unless its switch (`runSmoke`, `runAverage`, `runStress`, `runSpike`) is set to `false`, so this example runs the smoke profile only; the selected profiles run one after the other with the pause `delayBetweenScenarios` between them, also when a profile in the middle is switched off |
| `make soak-load-tests` | the soak flows in rounds, memory sampled after each round (see below) |
| `make restart-load-test` | restarts the app under load and fails when an accepted request is lost |
| `make lint-load-tests` | ESLint and Prettier on the load-test JavaScript |

Every run writes one self-contained HTML dashboard to `tests/Load/results/<prefix><scenario>.html` and prints K6's end-of-run summary with the statistics `avg,min,med,max,p(95),p(99)`. The prefixes are `smoke-`, `average-`, `stress-`, `spike-` and `all-`; a run of `make execute-load-tests-script` has none. The directory is git-ignored apart from its `.gitignore`. CI runs the smoke profile in four parallel shards (`SMOKE_SHARD_COUNT=4`, `SMOKE_SHARD_INDEX=1..4`: the scenario at position p of the sorted list belongs to the shard whose index is p modulo 4, 4 standing for 0), each against its own stack, and uploads each shard's directory as the artifact `load-test-results-<shard>` (14 days); the check `Smoke load tests` aggregates the shards and keeps its name. Without the two variables `make smoke-load-tests` runs every scenario.

The scenario script `execute-load-test.sh` in `tests/Load` is the single entry point of every runner. It exits with status 2 and prints its usage when the scenario is empty or unknown.

## Soak

`make soak-load-tests` runs every script of `tests/Load/soak` (except `restartUnderLoad`) in rounds and fails when a flow crosses its thresholds or the memory of the app or of a worker keeps growing; the rounds and tolerances are described at the top of `tests/Load/run-soak.sh`. `make soak-load-tests scenarios="socialLink setPassword"` runs some of them. It is not a gate of a pull request; the workflow `Soak` runs it every Sunday and on demand (`workflow_dispatch`). `publish.yml` publishes nothing without a green run of every scenario on `main` in the last 14 days. The memory budget of a process is 80 % of its smaller limit in test and production (`scripts/service/memory-budgets.py`).

| Scenario | The flow of one iteration |
| --- | --- |
| `avatar` | upload, serve (`GET /api/avatars/{key}`, `image/webp`), remove, `404` afterwards |
| `socialLink` | start a link, complete it through the callback, unlink (tombstone), refused social sign-in with the unlinked account (`409`) |
| `emailChange` | request a new address, then confirm it or cancel it (in turn) with the token of the mail |
| `setPassword` | social sign-up (an account without a password), `setPasswordUser`, sign-in with the new password |
| `graphqlErrors`, `mailFlow`, `notificationPublish`, `outboxRelay` | failing GraphQL requests; registration and reset mails; profile-change notifications; batch registrations |

The social flows use the provider stand-in: a code `soak.<base64url of an e-mail address>` names its own GitHub account with that address, so that each virtual user links its own.

## Adding a scenario

A scenario is one script and one configuration entry; no runner needs an edit.

1. Create `tests/Load/scripts/<scenario>.js`. Copy `tests/Load/scripts/health.js` and change the request and the checks. The script builds its options from the configuration through the helpers in `tests/Load/utils`.
2. Add `endpoints.<scenario>` to `tests/Load/config.json.dist` with the four profiles (`smoke`, `average`, `stress`, `spike`), each with `threshold`, `rps`, `vus` and `duration`, in the shapes of the table above.
3. Start with ceilings you can defend, then derive the budgets with the budget rule once a measurement exists.
4. Run `make execute-load-tests-script scenario=<scenario> runAverage=false runStress=false runSpike=false` (the smoke profile only), then `make smoke-load-tests`, which now includes the scenario.
5. Run `make lint-load-tests`. The JavaScript runs in K6, not in Node: only the K6 globals (`__ENV`, `__VU`, `__ITER`, `open`) exist, and `console` is forbidden.
6. Add the measurement to the table above.

Only the four budget values of the shipped configuration are protected in `config.json.dist`, and `utils/thresholdsBuilder.js` is protected as a file: run `make validate-configuration` when you change either.

The assistant skill `load-testing` shows the same steps with the example resource as its illustration.

## The scenarios

`tests/Load/scripts` holds one script for each operation of the PHP service's load suite (56 of 56; `oauthSocialCallback` runs against the provider stand-in, see below): the REST operations, the GraphQL operations, the OAuth and passkey routes, the documentation routes and `health`. Each has the four profiles in `config.json.dist`, a p99 budget (`threshold`, the PHP suite's value) and a p95 budget. The p95 budget is `p95` of the profile when it states one, otherwise 70% of its p99 budget, so that a slow median cannot hide behind a generous tail. The error budget is the checks rate (above 99%) of `utils/thresholdsBuilder.js`; scenarios that expect an error status (the unauthenticated routes expect 401) check that status, and K6's own `http_req_failed` is not a budget there.

The scenarios that need accounts create them in `setup()` through `POST /api/users/batch` with a service token (`serviceToken`; `execute-load-test.sh` and `run-soak-flow.sh` both get it from `mint-service-token.sh`, which asks the service of the isolated environment for one through the `client_credentials` grant of the seeded client `ID123` with `scope=users:create` (the batch endpoint needs the scope besides the role; `LOAD_TEST_SERVICE_SCOPE` overrides it), because the service accepts only service tokens it issued and stored; a `serviceToken` already set is used as it is), sign them in when the scenario needs tokens, and hand them to the iterations as setup data; nothing is written to disk, so the stock K6 image is enough. The scenarios that read mails (`confirmUser`, `resetPasswordConfirm`, the GraphQL equivalents) read them from the web API of Mailpit, published on `LOAD_TEST_MAILPIT_PORT` (default `18025`) of the isolated environment, after `setup()` has waited for a quiet mailbox, so that the mails of an earlier step cannot be taken for their own. The isolated environment runs the `outbox-relay`, `mail-relay` and `consumer` workers for them (the consumer with `ACCOUNT_NOTIFICATIONS_ENABLED=true`).

### `createUserBatch`: the offered rate

`POST /api/users/batch` hashes the password of every member of a batch with Argon2id, at the OWASP minimum (19,456 KiB of memory, 2 passes, 1 lane). One hash costs about 20 to 25 ms of CPU. The hashing runs on the blocking pool, at most one hash per CPU, so a 4-vCPU pod hashes roughly 160 to 200 passwords per second in theory. Measured with K6, with the service and its dependencies on the same 4-vCPU virtual machine, the app used 200 to 300% CPU and sustained about 10 to 11 batches of ten per second (100 to 110 hashes per second).

The profiles of the PHP template offered 10, 50, 100 and 200 batches per second (100 to 2000 hashes per second). On the 4-vCPU and 15 GB virtual machine, in two runs, `smoke` and `average` passed (average p50 4.6 to 5.2 s, p99 5.8 to 6.4 s), and `stress` and `spike` failed the checks threshold, because their requests reached the 10 s request budget of the service:

| Run | `stress` checks passing | `spike` checks passing | Failed requests overall |
| --- | --- | --- | --- |
| A | 79.32% | 43.06% | 26.8% |
| B | 60.15% | 31.92% | 37.4% |

The p50 of `stress` and `spike` was 8.6 to 10 s in both runs.

A probe of the `stress` profile alone (local 4-vCPU and 15 GB virtual machine, production image, `BUILD_IMAGE=0`, 2026-12-20) found the single-pod maximum:

| Offered batches per second | p95 | p99 | Errors | Dropped iterations | Served batches per second |
| --- | --- | --- | --- | --- | --- |
| 8 | 724 ms | 798 ms | 0 | 0 | 8 |
| 12 | 1.46 s | 1.53 s | 0 | 50 | about 10 |
| 16 | 1.98 s | 2.07 s | 0 | 131 | about 11 |

The owner decided on 2026-12-20 to size the profile to one pod. The rule: `stress` is 70 to 80% of the measured single-pod maximum (8 per second), `spike` is at most 1.5 times `stress` (12 per second), `average` is below `stress` (5 per second), and `smoke` stays at 10 per second, which passes because its burst lasts 10 seconds. The virtual users are twice the rate, so that K6 does not drop iterations while a batch takes about one second:

| Profile | Batches per second (before, now) | Virtual users (before, now) |
| --- | --- | --- |
| `smoke` | 10, 10 | 10, 10 |
| `average` | 50, 5 | 50, 10 |
| `stress` | 100, 8 | 100, 16 |
| `spike` | 200, 12 | 200, 24 |

The thresholds and the `batchSize` did not change. All four profiles then ran in one run on the same machine (2026-12-20): 544 of 544 checks passed with no failed request, and the p99 values were 872 ms (`smoke`), 407 ms (`average`), 1.51 s (`stress`) and 1.95 s (`spike`), within the budgets of 6000, 10000, 50000 and 60000 ms, which did not change.

The capacity grows horizontally: each pod added to the deployment adds about 10 batches per second at this hashing cost. The batch endpoint is a service-to-service seeding path, so a higher rate is met by adding replicas, and not by lowering the Argon2id cost. The decision is recorded in `specs/621-rust-rewrite/deviations.md`.

### `oauthSocialCallback` and the provider stand-in

The scenario starts a GitHub sign-in and sends the callback with `code=load-user`, as the PHP scenario does. The callback exchanges the code and reads the account at the provider, which a load run must not do on the internet. The override file therefore starts `provider-stub` (`tests/schemathesis/provider_stub.py`, run by the pinned `PYTHON_IMAGE`), which answers `/<provider>/token`, `/<provider>/userinfo` and `/github/emails` for any code with a verified address, and sets `OAUTH_PROVIDER_BASE_URL=http://provider-stub:8080` for the app (`ProviderUrls::sandbox`). Production configuration refuses `OAUTH_PROVIDER_BASE_URL` (the service does not start in `prod` with it set), so the stand-in cannot reach a real deployment. The e2e suite still stands in for the provider in process (`FakeProvider`).

The same stack serves `make schemathesis-validate`: its hooks file `tests/schemathesis/hooks.py` starts a real flow (`GET /api/auth/social/{provider}`) before each callback request and sends the state and the flow cookie of that flow, because the state of the OpenAPI example is rightly refused (422 `invalid_state`). The hooks also add the seeded OAuth client to a token request that names none and make the e-mail address of a registration unique, so that a schema-valid request is not rejected for a reason the contract cannot state. The target runs `scripts/service/schemathesis-seed.sh` inside the stack: it runs two seed commands through `docker-compose.schemathesis.yml`, in an image that compose builds from the Dockerfile target `fixtures` (the binary with the `test-fixtures` feature, never shipped): `seed-schemathesis` (a confirmed actor, a confirmed target and a confirmed account with two-factor authentication, all with well-known identifiers; the secret of the last one is a well-known TOTP secret that the command encrypts with `TWO_FACTOR_ENCRYPTION_KEY`, the key of the service under test; it refuses to run unless `APP_ENV` is `schemathesis` or `test`) and `seed-oauth-client`, and mints a service token for the run. The service under test stays the production image, which contains no seed command. The hooks sign in as the actor to send `Authorization: Bearer <token>` on the operations that need one, use the service token for the batch, put the seeded identifier in a valid `{id}` and give an update the seeded password as the current one. `POST /api/2fa/recovery-codes` acts as the two-factor account only: the hooks sign in with the password, then complete `POST /api/signin/2fa` with a TOTP code computed with the Python standard library; the service spends the time step of an accepted code, so the hooks remember the last step they sent and use only a later one (the previous step first, then the current one, otherwise they wait for the next step).

## Soak and restart

`tests/Load/soak` holds the long-running flows: `avatar` (upload, serve and delete), `emailChange`, `graphqlErrors`, `mailFlow` (registrations and password resets, which feed the outbox relay and the mail relay), `notificationPublish` (profile updates, which the consumer turns into account notifications that the outbox relay publishes), `outboxRelay` (batch registrations, one outbox row per user), `setPassword` (a social sign-in that creates an account, its first password and a sign-in with it) and `socialLink`. `make soak-load-tests` (or `tests/Load/run-soak.sh [scenario...]`) runs each of them in rounds (`SOAK_ROUNDS`, default 6; `SOAK_DURATION`, default 60 seconds at `SOAK_RPS`, default 10) and reads the resident memory of `app`, `outbox-relay`, `mail-relay` and `consumer` after each round. Growth is judged on the sample taken 60 seconds after a round (`SOAK_SETTLE_SECONDS`): 5 seconds after it, the app may still hold 19 MiB Argon2 buffers, which it returns while idle. The sample at 5 seconds is kept in the `rss_at_5s_kb` column for information. The first two rounds are warm-up. The run fails when a flow crosses its thresholds, when a target grows by more than 8 MiB from one round to the next, or by more than 32 MiB over the rounds after the warm-up. It also fails when a target holds more than its budget, 80 % of the memory limit of its container in `values-prod.yaml` (`scripts/service/memory-budgets.py`; `SOAK_BUDGETS_KB` replaces the budgets). The samples go to `tests/Load/results/soak.csv`.

`make restart-load-test` restarts the `app` of the isolated environment 15 seconds into a 40-second sign-in load and fails when a request that the service accepted gets no answer (a reset, an end of stream, a timeout or a 5xx; `lost_requests` of `soak/restartUnderLoad.js`). A request that finds nothing listening is refused, not lost, and is counted as `refused_requests`: the service drains in-flight requests within the 15 seconds of `stop_grace_period`, and the client retries what was refused.

## The isolated environment

Schemathesis and K6 run against the production image in a compose project of their own, `<project>-load`, never against the development stack. The project has its own network and volumes, publishes no port of the database or of another backing service, and publishes the service on `LOAD_TEST_APP_PORT` (default `18081`). The development service on port 8081 is a debug build and keeps running next to it.

A measurement with `BUILD_IMAGE=0` uses the image that already has the tag `APP_IMAGE`. A local `make build-prod-image` or `make image-scan` puts a thin LTO image there, so build it with `make build-prod-image IMAGE_PROFILE=release` first.

`scripts/with-load-test-stack.sh` builds the production image (unless `BUILD_IMAGE=0`), starts the project and waits until it is healthy, prepares the database, runs the given command with `API_HOST=localhost` and `API_PORT=$LOAD_TEST_APP_PORT`, and always removes the project with its volumes, also when the command fails. When the command fails (a crossed K6 threshold, a failed Schemathesis check), it prints a line with the exit status and the logs of the project, the service's included, to standard error before it removes the project, and exits with the status of the command. It exits with status 2 and prints the logs when the environment does not become healthy.

The override file `docker-compose.load_test.override.yml` also prepares what the image does not hold. A one-shot `keygen` service writes an ephemeral RSA key pair for the access tokens and one for the OAuth server into a volume that the service mounts read-only at `/run/secrets`, and the service gets a test-only `TWO_FACTOR_ENCRYPTION_KEY`, so that `/api/health` answers 200. It also lifts every `*_RATE_LIMIT_MAX_REQUESTS` limit to its maximum and raises `HTTP_MAX_BODY_BYTES` to 1 MiB, because the Schemathesis run sends more requests and larger bodies than the production defaults allow. None of this touches the defaults of the image. The service also stores its avatars on a tmpfs (`AVATAR_STORAGE_DRIVER=local`): only the local driver serves avatars itself, which the `getAvatar` scenario measures; with the `s3` driver of production the avatars are served from the CDN of `AVATAR_PUBLIC_BASE_URL` and `GET /api/avatars/{key}` answers 404. The workers do not touch avatar files.

The override also puts PgBouncer in the load stack: the app and the three workers reach the database through the `pooler` service (`pooler:6432`, `DATABASE_POOLED=true`), as they do in production, and only `migrate` stays on the direct connection. The pooler reads `scripts/compose/pgbouncer/pgbouncer.load.ini`: transaction mode, `default_pool_size` 20, `reserve_pool_size` 5, `max_prepared_statements` 200, the three timeouts in `track_extra_parameters` and `query_wait_timeout` 5, the values of the production Pooler. The pooler tests of the development stack keep their own, smaller `pgbouncer.ini`.

To test a service that already runs elsewhere, call the runners directly with `API_HOST` and `API_PORT` set; no environment is started then.
