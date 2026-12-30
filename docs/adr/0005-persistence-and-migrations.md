# 0005. Persistence and migrations

Planning decisions: AD-08 (persistence and transactions), AD-20 (migration policy), US-ADR-9 (transactional outbox).

Amended 2026-12-20: events go through the transactional outbox with at-least-once delivery, not after the save; see [0013](0013-leased-claim-outbox-relay.md).

## Context

The template needs a SQL adapter that can be checked at compile time, a service that starts while the database is down, and a migration approach that does not repeat the PHP defect of migrating on start. The PHP template has no entity, so a unit of work would have no user.

## Decision

`sqlx` with compile-time checked queries and committed offline metadata in `.sqlx/`, so a build needs no database. One lazily created pool, with a maximum connection count, an acquire timeout and a statement timeout taken from the configuration. Repository adapters own SQL, row structs and error translation; Domain types carry no sqlx derive. Each repository method is one statement and therefore atomic, and one command changes one aggregate. A command that raises events writes them to the outbox (`outbox_messages`) in the same transaction as the aggregate change, and the leased-claim relay publishes them to Kafka afterwards (see [0013](0013-leased-claim-outbox-relay.md)).

Migrations are plain SQL in `migrations/`, as reversible pairs `<UTC timestamp>_<snake_case_name>.up.sql` and `.down.sql`, embedded in the binary. The service never migrates on `serve`. `service migrate` applies pending migrations after a bounded wait for the database, and `service migrate revert` reverts the most recent one. After a rollback `service migrate` accepts applied migrations that are newer than its own newest one, and only those; `revert` refuses while it does not know every applied one. An applied migration is never edited. Each migration belongs to one bounded context and touches only that context's tables.

## Consequences

An event is stored or lost together with the change that raised it, so delivery is at least once: a duplicate is possible and every consumer deduplicates (`processed_messages`). A publication failure never fails the command; the relay retries the row. The lazy pool lets `serve` start and answer `/ping` while the database is down. Embedding migrations means the production image needs neither `sqlx-cli` nor the directory; a build script makes cargo re-embed a new file. Changing a query requires regenerating the offline metadata.

Alternatives rejected: SeaORM and Diesel, a transactional port before any use case needs one, migrating on start, a second migration tool, one migration directory per context and a `migrate status` command.
