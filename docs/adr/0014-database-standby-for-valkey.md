# 0014. Database standby for Valkey

Request of the owner, 2026-12-30 (issue 573). It changes what [ADR 0006](0006-health-and-liveness.md) says of the cache: a loss of Valkey alone no longer fails readiness.

## Context

The rate limiters, the lockout of the sign-in, the lockout of the second factor, the resend limits and the states of the social sign-in live in Valkey. When it did not answer, every counted request and every sign-in got 503, a second-factor check 500, and `GET /api/health` failed on all web pods at once. One lost server was a full outage, although PostgreSQL holds everything that a request needs.

## Decision

1. **A standby behind the same ports.** `shared_infrastructure::fallback` implements `TokenBucketStore` and `KeyValueStore` over Valkey first and PostgreSQL second. No use case knows of it. The read cache writes nothing to PostgreSQL; it asks the same breaker and takes a skipped call for a miss.
2. **One breaker per process**, a pure state machine in the domain layer (`shared_domain::breaker`) that is given the time: five failures in a row open it, it stays open 5 seconds, then one call probes. The numbers are constants. A failed call below the threshold is answered by PostgreSQL too.
3. **Two unlogged tables** with hashed keys. A token is taken by one statement with the algorithm and the clock of the caller; a failure is counted in one short transaction. The timeouts are startup options of a pool of its own with 4 connections, because `SET LOCAL` and a shared pool are both ruled out: the first by the pooler rules of this repository, the second because an outage of Valkey would then take connections from the features.
4. **Security does not get weaker.** A check of a lock and a consumption of a state ask both stores also while Valkey answers. A removal reaches both stores; one that Valkey missed is noted and made good before the key is next believed. The generation of an account is written to both. Without PostgreSQL everything fails closed as before.
5. **Readiness** passes while the standby answers. The canary checks still see each failure of Valkey, and `canary-health` also reads the breaker, so a version that cannot reach Valkey is stopped.

## Consequences

- Every check of a lock costs one read of PostgreSQL also in normal times, and the lockouts and the social sign-in now need PostgreSQL as well as one of the two stores. A sign-in reads its account there anyway.
- Counts are not merged. An outage gives a guesser at most one more budget for the running window, however often the breaker switches. A lock that only Valkey holds is not seen during an outage. Closing both gaps means writing every count to both stores at all times, which costs a write per request in normal times; that was rejected.
- A crash or failover of PostgreSQL empties the tables. A removal that was noted there is lost with them, and the lock in Valkey then holds until it expires: too strict, never too open.
- All requests of one bucket update one row, one after the other. Half of each page is left free so that the updates stay on it. Measured on a machine with 4 CPUs that ran everything: one row takes 34,000 updates a second from 4 connections, as many as 100,000 rows take, and 99.99% of the updates were HOT. With 300 counted requests, 10 sign-ins and 2 health checks a second through PgBouncer, no request failed:

| Valkey | p95 of a counted request | p95 of a sign-in | p95 of the health check |
| --- | --- | --- | --- |
| answers | 0.8 ms | 14 ms | 3 ms |
| is stopped | 2.3 ms | 16 ms | 4 ms |
| hangs 4 seconds after the start, for 13 seconds | 2.5 ms (p99 2.3 s) | 2.3 s | 2.3 s |

The 2.3 seconds are what the first requests wait before the breaker opens, with the timeouts of production.

Alternatives rejected: letting requests through uncounted (a guesser only has to disturb Valkey); counting in the memory of each process (as many budgets as pods, and a lock on one pod only); a second Valkey (the platform runs Sentinels already, and the losses seen were of the way to it).
