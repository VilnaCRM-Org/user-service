# 0013. Leased-claim outbox relay

Decision of the owner, 2026-12-20 (recorded in `specs/621-rust-rewrite/deviations.md`). Builds on US-ADR-9 of the planning bundle (transactional outbox, at-least-once delivery) and on FR-11 and FR-13.

## Context

The relay read a batch of `outbox_messages` with `SELECT ... FOR UPDATE` and kept that transaction open while it published each row to Kafka. A broker stall therefore left a backend `idle in transaction` for as long as the publish timeouts added up. Such a backend holds its row locks, one pooled server connection (PgBouncer in transaction mode cannot reuse it) and, because it has a snapshot, the `xmin` horizon of the whole database: vacuum cannot remove a dead tuple of any table while it lasts, which bloats `auth_sessions`, the token tables and the outbox itself. The lock had no `SKIP LOCKED`, so a second relay waited behind the first; that was the way the order of the events of a user was kept.

## Decision

The relay claims rows under a lease and holds no transaction while it publishes.

1. **Claim.** One `UPDATE` (one short implicit transaction) stamps `claim_token` (a new UUID for each claim) and `claimed_until = now() + OUTBOX_LEASE_MS` on up to `OUTBOX_BATCH_SIZE` rows that are unpublished, whose lease is free or spent, and that have no earlier unpublished row of the same `record_key`. The rows are picked with `ORDER BY position LIMIT n FOR UPDATE SKIP LOCKED`, so concurrent relays take disjoint rows and the lock lasts one statement.
2. **Publish.** The relay publishes in order of position through the idempotent producer (`acks=all`, `enable.idempotence`), with no transaction and no connection from the pool. One publish takes at most `KAFKA_DELIVERY_TIMEOUT_MS`; `OUTBOX_LEASE_MS` must be longer (the configuration rejects `0` and any value that does not exceed it), and the relay stops a batch when the lease left no longer covers one more publish.
3. **Mark.** One `UPDATE` sets `published_at` on the acknowledged rows and clears the claim on the rest (after a failure or a spent lease), but only on rows with `claim_token` equal to its token and `claimed_until` equal to the value it was given. A relay whose lease ran out, and whose rows another relay claimed, matches nothing; it reports the rows as not marked (`user_service_outbox_publish_failures_total{reason="lease_lost"}` and a warning) and the other relay publishes them again.

The per-key order is a property of the claim, not of a lock: a row is claimable only when `NOT EXISTS` an unpublished row of the same key with a lower position, claimed or not. Rows of one key therefore leave one at a time, in order, however many relays run; a batch holds at most one row of a key, so the relay asks again at once after any batch that published something. Two migrations support it: `20271221005000` adds the two nullable columns (nothing is rewritten, neither column is indexed, so a claim is a HOT update whenever the page has room) and `20271221005100` builds the partial index `outbox_messages_unsent_key_idx (record_key, position) WHERE published_at IS NULL` concurrently. The guard is one probe of that index per candidate row.

## Consequences

- A stalled broker leaves no `idle in transaction` relay backend and no `backend_xmin`; the relay holds a pooled connection only for the two statements.
- Several relays can run: each row has one holder for the length of a lease. A crashed relay delays its rows by at most `OUTBOX_LEASE_MS`.
- Delivery stays at least once. A duplicate appears when a relay publishes and loses its lease before it marks (a pause longer than the lease), or when the process dies between the broker acknowledgement and the mark. Every consumer deduplicates on `(event_id, event_type)` through `processed_messages` (`service consume`, which claims each message in the log before it runs a handler); the records of the `notifications` topic carry a deterministic envelope id for the reader of that topic, which is outside this repository. A duplicate therefore changes nothing here. A duplicate of an earlier row can reach the broker after a later row of the same key, because the lease was lost; the handlers are idempotent and do not depend on the order of duplicates.
- A claim costs one `UPDATE` of the claimed rows and the mark another, so a broker outage writes the batch twice per `OUTBOX_POLL_INTERVAL_MS` (claim, then release). The columns are not indexed, so these updates are HOT when the pages have room; a lower `fillfactor` for `outbox_messages` raises that share (see the storage tuning of the churn tables).
- The guard costs one index probe per candidate. A run of many unpublished rows of one key at the head of the backlog is skipped one probe each (30,000 rows of one key: 0.22 s per claim); a single key does not produce such runs in practice.

Alternatives rejected: a single relay replica (Kubernetes Lease or `replicas: 1`), which gives up the second relay and leaves order to deployment; `idle_in_transaction_session_timeout` on the relay role alone, which only ends the damage after the timeout; claiming with advisory locks, which a pooler in transaction mode does not keep.
