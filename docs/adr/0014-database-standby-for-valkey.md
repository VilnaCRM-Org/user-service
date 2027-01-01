# 0014. Database standby for Valkey

Request of the owner, 2026-12-30 (issue 573). It changes what [ADR 0006](0006-health-and-liveness.md) says of the cache: a loss of Valkey alone no longer fails readiness.

## Context

The rate limiters, the lockout of the sign-in, the lockout of the second factor, the resend limits and the states of the social sign-in live in Valkey. When it did not answer, every counted request and every sign-in got 503, a second-factor check 500, and `GET /api/health` failed on all web pods at once. One lost server was a full outage, although PostgreSQL holds everything that a request needs.

## Decision

1. **A standby behind the same ports.** `shared_infrastructure::fallback` implements `TokenBucketStore` and `KeyValueStore` over Valkey first and PostgreSQL second. No use case knows of it. The read cache writes nothing to PostgreSQL; it asks the same breaker and takes a skipped call for a miss.
2. **One breaker per process and Valkey server**, a pure state machine in the domain layer (`shared_domain::breaker`) that is given the time: five failures in a row open it, it stays open 5 seconds, then one call probes. The numbers are constants. A failed call below the threshold is answered by PostgreSQL too.
3. **Two unlogged tables** with hashed keys. A token is taken by one statement with the algorithm and the clock of the caller; a failure is counted in one short transaction. The timeouts are startup options of a pool of its own with 4 connections, because `SET LOCAL` and a shared pool are both ruled out: the first by the pooler rules of this repository, the second because an outage of Valkey would then take connections from the features.
4. **Security does not get weaker.** A check of a lock and a consumption of a state ask both stores also while Valkey answers. A lock that Valkey sets, or that a failure meets there, is copied to PostgreSQL for the time that is left, and the use fails when the copy does: Valkey counts nothing while its lock stands, so without the copy one lost read would let guesses through that neither store counts. A removal reaches both stores; one that Valkey missed is noted and made good before the key is next believed, and failures are counted in PostgreSQL until then. A password reset leaves a note of about 30 seconds in PostgreSQL before it lifts the lock there, so a copy that was under way is withdrawn, also when Valkey fails in the same moment, and a newer lock of Valkey is copied in its place. Each copy has a value of its own and only that value is withdrawn, never a newer lock. The generation of an account is written to both. Without PostgreSQL everything fails closed as before.
5. **Readiness** passes while the standby answers. `canary-valkey-failures` still sees each failed use of Valkey that decides a request, not the call of the health check itself and the read cache, and `canary-health` also reads the breaker, so a version that cannot reach Valkey is stopped. A separate server for the lockouts is seen only once the canary serves a sign-in or a second-factor check.

## Consequences

- The lockouts and the social sign-in ask PostgreSQL also in normal times: a check of a sign-in lock three short reads, a counted failure three, a consumed state one delete and one insert. A failed sign-in checks the lock twice, reads the generation of the account once and counts for the network and for the account: 13 reads when the account has no lock, no generation and no removal that is still due, and a few more otherwise. They now need PostgreSQL as well as Valkey or its standby. A sign-in reads its account there anyway.
- Counts are not merged. An outage gives a guesser at most one more budget for the running window, however often the breaker switches, plus the first guess that Valkey answers with its lock, which no store counts, and those in flight at that moment. A Valkey that comes back empty starts a new budget each time. A lock without a copy, because the answer of Valkey was lost or an older release set it, is not seen during an outage; the first failure that Valkey answers copies it. Merging the counts means writing every count to both stores at all times, which costs a write per request in normal times; that was rejected. When a password reset, a new lock and a failure of Valkey meet in the same moment, the new lock can be left without its copy: it holds again when Valkey is back.
- A crash or failover of PostgreSQL empties the tables. A lock that was set there during an outage is lost; one that Valkey set outlives the loss of either store once it has its copy. A removal that was noted there is lost too, and the lock in Valkey then holds until it expires. A social state that a timed-out write left in both stores could be consumed a second time; the code of the provider that belongs to it works only once.
- The read cache of a process that missed a removal is not believed until its entries have expired. Another process does not learn of the missed removal and can show the old entry for up to 10 minutes, as before this change. Sessions are checked in PostgreSQL first.
- The pool of the standby is separate, but behind PgBouncer both pools share its server connections.
- All requests of one bucket update one row, one after the other. No updated column is indexed, so the updates can stay on their page (HOT). Measured on a machine with 4 CPUs that ran everything: one row takes 31,000 updates a second from 4 connections, about as many as 100,000 rows take, and 99.4% of the updates were HOT. A fill factor of 50 gained less than 10% and was left out. With 300 counted requests, 10 sign-ins and 2 health checks a second through PgBouncer, no request failed:

| Valkey | p95 of a counted request | p95 of a sign-in | p95 of the health check |
| --- | --- | --- | --- |
| answers | 0.8 ms | 14 ms | 3 ms |
| is stopped | 2.3 ms | 16 ms | 4 ms |
| hangs 4 seconds after the start, for 13 seconds | 2.5 ms (p99 2.3 s) | 2.3 s | 2.3 s |

The 2.3 seconds are what the first requests wait before the breaker opens, with the timeouts of production.

Alternatives rejected: letting requests through uncounted (a guesser only has to disturb Valkey); counting in the memory of each process (as many budgets as pods, and a lock on one pod only); a second Valkey (the platform runs Sentinels already, and the losses seen were of the way to it).
