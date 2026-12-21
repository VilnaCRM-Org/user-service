# Performance optimization report

Issue #621. Scope: the service binary, its allocator and release profile, measured with the repository K6 scenarios.

## Method and limits

- Environment: 4 vCPU container, no Docker. PostgreSQL 16, a Redis 7 server standing in for Valkey, a single-node Apache Kafka 4.0 and K6 2.3.0 ran natively next to a release build of the service (`APP_ENV=test`, production Argon2id parameters: 19 MiB, 2 passes, 1 lane; rate limits lifted as in `docker-compose.load_test.override.yml`). There was no PgBouncer, so the pooler-mode behaviour was not measured.
- Profile: `average` (50 RPS, 30 s plateau) of 19 scenarios. The scenarios that read mail were not run: there was no Mailpit. Database and cache were reset before each full run; the service was not restarted between scenarios, so a peak RSS includes memory retained from earlier scenarios.
- CPU is the CPU time of the service process over the scenario, including the scenario's setup. Numbers come from one run per build on a shared host: differences under about 5 percent are noise.
- `health` fails the repository threshold when the stack is unhealthy; here it passed.
- Not run in this container: `e2e-tests`, `check-crate-isolation` (no `cargo-hack`), `image-scan`, the image build, and the 100 percent coverage gate (11 integration tests need MinIO, Mailpit or the flag server; the other 5619 tests passed). `lint-rustdoc` fails on a link to a private item in `crates/shared/infrastructure/src/valkey.rs`, which this work did not touch.

## Findings

1. Every authenticated path is bound by the Argon2id hash: about 14 to 16 ms of raw CPU per hash and about 22 ms per request in the service, at the OWASP minimum. It was not changed.
2. A request makes 5 to 8 SQL statements (`createUser`: 8 including BEGIN and COMMIT, one transaction; `getUser`: 2 reads). The database is not on the critical path at this load.
3. Hashing is already bounded by a semaphore of one permit per CPU and runs on blocking threads.
4. With the system allocator the 19 MiB hash buffers stay in per-thread arenas: peak RSS reached 305 MiB at 50 RPS.

## What changed

| Commit | Change | Effect |
| --- | --- | --- |
| `perf(#621): link the release binary with fat LTO and one codegen unit` | `lto = "fat"`, `codegen-units = 1` | binary 49.4 MB to 37.3 MB, idle RSS 32 to 26 MiB; latency unchanged within noise |
| `perf(#621): use mimalloc as the global allocator` | `mimalloc` in the `service` binary | see table |

Before and after (baseline: release profile with `strip` only and the system allocator; after: both commits). Values are before → after.

| scenario | p50 ms | p95 ms | p99 ms | RPS | CPU s | peak RSS MiB |
| --- | --- | --- | --- | --- | --- | --- |
| health | 1.2 → 1.0 | 1.8 → 1.9 | 2.6 → 2.3 | 20.2 → 20.2 | 0 → 0 | 32 → 52 |
| apiEntrypoint | 0.7 → 0.5 | 0.9 → 0.7 | 1.0 → 1.0 | 41.6 → 41.6 | 0 → 0 | 33 → 52 |
| apiDocs | 0.6 → 0.5 | 0.9 → 0.7 | 1.1 → 0.9 | 41.6 → 41.6 | 0 → 0 | 34 → 50 |
| createUser | 23.1 → 20.4 | 27.3 → 24.2 | 31.5 → 26.7 | 41.7 → 41.7 | 26 → 23 | 112 → 112 |
| signin | 24.6 → 24.8 | 190.1 → 176.8 | 292.3 → 261.6 | 4.5 → 4.5 | 5 → 5 | 190 → 133 |
| getUser | 24.7 → 21.7 | 54.6 → 47.1 | 277.1 → 266.2 | 54.8 → 57.0 | 56 → 50 | 266 → 134 |
| getUsers | 24.4 → 22.4 | 53.7 → 49.1 | 284.8 → 251.6 | 54.6 → 57.1 | 57 → 50 | 305 → 154 |
| refreshToken | 23.1 → 23.2 | 41.1 → 38.2 | 215.2 → 190.4 | 12.6 → 12.6 | 8 → 8 | 305 → 152 |
| updateUser | 27.0 → 24.7 | 57.7 → 48.3 | 270.8 → 256.2 | 54.0 → 56.1 | 83 → 75 | 305 → 152 |
| replaceUser | 25.6 → 24.1 | 55.0 → 49.5 | 284.3 → 247.2 | 54.4 → 57.2 | 81 → 73 | 305 → 153 |
| deleteUser | 25.4 → 23.5 | 56.3 → 51.4 | 282.7 → 272.2 | 54.0 → 55.5 | 59 → 55 | 305 → 153 |
| getAvatar | 0.9 → 0.6 | 1.3 → 0.9 | 1.6 → 1.1 | 41.7 → 41.7 | 1 → 0 | 250 → 73 |
| cachePerformance | 24.4 → 23.2 | 52.7 → 49.4 | 282.1 → 242.8 | 55.9 → 57.9 | 58 → 51 | 287 → 173 |
| oauth | 2.7 → 2.2 | 3.8 → 2.8 | 4.7 → 3.3 | 41.7 → 41.7 | 2 → 2 | 288 → 53 |
| signout | 22.1 → 22.5 | 44.8 → 42.9 | 221.0 → 217.8 | 12.6 → 12.6 | 8 → 8 | 288 → 174 |
| graphQLCreateUser | 21.6 → 21.7 | 25.2 → 25.4 | 26.9 → 27.6 | 41.7 → 41.7 | 25 → 24 | 290 → 154 |
| graphQLSignin | 22.5 → 24.5 | 177.9 → 171.8 | 260.3 → 276.0 | 4.5 → 4.5 | 5 → 5 | 309 → 156 |
| graphQLGetUsers | 25.6 → 24.9 | 55.7 → 55.8 | 260.3 → 287.2 | 54.7 → 54.6 | 57 → 56 | 328 → 171 |
| graphQLGetUser | 22.4 → 23.6 | 49.8 → 50.7 | 269.7 → 269.2 | 56.0 → 55.8 | 53 → 53 | 347 → 183 |
| graphQLRefreshToken | 22.1 → 25.3 | 44.8 → 45.3 | 245.9 → 250.8 | 12.5 → 12.5 | 8 → 9 | 347 → 183 |

Idle RSS rose from 26 to about 52 MiB with mimalloc, a fixed cost against a peak that halves under hashing load.

## Rejected ideas

- Reusing the Argon2 memory blocks across hashes (`hash_password_into_with_memory`): 5 to 9 percent of the hash in a microbenchmark, within noise at four threads, and it would pin up to 19 MiB per permit.
- `MALLOC_MMAP_THRESHOLD_` / `MALLOC_TRIM_THRESHOLD_` on glibc: peak RSS down 55 percent but p50 up 12 to 15 percent and CPU up 15 percent from page faults.
- Fewer queries per request: a saving of a fraction of a millisecond against a 20 ms hash; the extra reads belong to the uniqueness and authentication rules.
- Weaker Argon2id parameters: out of scope, below the OWASP minimum.

## Recommendations

- Applied: Helm `resources.requests.cpu` rose from 100m to 500m, approved by the PR owner after reading this report. A hash needs a full core for about 20 ms, so with a 100m request the 70 percent target of the HPA is 70m: a few sign-ins crossed it and added pods for a burst that was already over. With 500m the target is 350m of sustained use, and the scheduler reserves the CPU a hash needs. The cost: at `maxReplicas: 6` the reserved CPU rises from 0.6 to 3 cores.
- Re-run the suite through PgBouncer and with the mail scenarios in the Docker-based stack (`make average-load-tests`) to confirm these numbers on the reference environment.

## Protected configuration

No protected file was changed.
