# PRD: account notification events on the company Kafka bus

Predecessors: [`research.md`](research.md), [`product-brief.md`](product-brief.md).
Issue acceptance criteria are AC1 to AC5 of the body, AC6 to AC9 of the comments of 2026-11-27 and 2026-11-28.

## Acceptance criteria of the issue (as implemented)

| Id  | Criterion                                                                                                                                                                                            |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| AC1 | Each change in the table publishes exactly one notification event, addressed to the affected user.                                                                                                   |
| AC2 | `data` holds a stable type code and its parameters only; never a password, token, recovery code, one-time code or e-mail address (`email` and `previousEmail` of `UserUpdatedEvent` are not copied). |
| AC3 | The envelope `id` is stable per domain event, so a retried publish can be deduplicated by the client (notification-service does not deduplicate; clients dedupe by `id`).                            |
| AC4 | A failed publish never fails the operation that caused it; the publish is retried.                                                                                                                   |
| AC5 | `UserUpdatedEvent` says whether the full name changed.                                                                                                                                               |
| AC6 | The envelope `id` is a lowercase UUID (v7 recommended); the generator is checked.                                                                                                                    |
| AC7 | The types are registered in notification-service's registry and its conformance samples run in CI (notification-service#22).                                                                         |
| AC8 | Integration test: changing the password publishes exactly one `user.account.password_changed` envelope, owner as audience, no e-mail, a retry does not duplicate it.                                 |
| AC9 | Covered end to end by scenario 2 of notification-service#25.                                                                                                                                         |

> Assumption: AC7 and AC9 live in notification-service and cannot be completed in this repository; this change
> delivers what they need (catalogue below, conformance-ready envelopes) and lists them as open points.
>
> Assumption: AC6 "v7 recommended" is satisfied by the hard rule of the parser (lowercase hyphenated UUID). Several domain
> events of one command share one event id, so a UUID v5 over the event id and the type is the only id that is both stable
> and unique per notification; a v7 would change on every retry.
>
> Assumption: AC8 "Kafka testcontainer" is met with the `kafka` compose service (Docker is the existing test platform
> of this repository; no PHP testcontainers library is in the stack).

## Functional requirements

| Id   | Requirement                                                                                                                                                                                                                                                                                                        | Covers            |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------- |
| FR1  | `AccountNotificationEventSubscriber` subscribes to `PasswordChangedEvent`, `PasswordResetConfirmedEvent`, `EmailChangedEvent`, `UserUpdatedEvent`, `TwoFactorEnabledEvent`, `TwoFactorDisabledEvent`, `AllSessionsRevokedEvent` and queues one `PublishAccountNotificationMessage` per notification.               | AC1               |
| FR2  | `UserUpdatedEvent` carries `fullNameChanged`; `UpdateUserCommandHandler` computes it from the initials before and after the update; only a change produces `user.account.name_changed`. `PasswordChangedEvent` carries the owner's `userId`.                                                                       | AC1, AC5          |
| FR3  | The envelope is `id`, `type`, `occurredAt` (UTC), `userId`, `data` (`code`, optional `params`); `BusEnvelope` refuses a value the notification-service parser would skip.                                                                                                                                          | AC1, AC2, AC6     |
| FR4  | `data` is built only from the code and, for `user.account.all_sessions_revoked`, `reason` and `revokedCount`; no other field of a domain event is read.                                                                                                                                                            | AC2               |
| FR5  | The envelope id is a UUID v5 of the domain event id and the type, in a fixed namespace; the same domain event always gets the same id; two notifications of one command get different ids.                                                                                                                         | AC3, AC6          |
| FR6  | The subscriber only queues on the `notification-events` Messenger transport; a failing queue is contained by `DefensiveEventSubscriberDecorator`.                                                                                                                                                                  | AC4               |
| FR7  | A worker publishes the queued envelope with `RdKafkaBusEnvelopePublisher` (idempotent, `acks=all`, record key = owner id) and fails the message when the broker does not acknowledge in time; Messenger retries with backoff (8 retries, 1 s to 5 min) and then keeps the message in `failed-notification-events`. | AC4               |
| FR8  | Brokers, topic, client id, security protocol, SASL settings, delivery timeout and the two queue DSNs come from environment variables, documented for Kubernetes.                                                                                                                                                   | NFR3              |
| FR9  | `make start` starts a single-node Kafka for local work and CI.                                                                                                                                                                                                                                                     | AC8               |
| FR10 | The workspace model shows the relationship user-service to the Kafka bus to notification-service.                                                                                                                                                                                                                  | architecture sync |
| FR11 | Kill switch `ACCOUNT_NOTIFICATIONS_ENABLED` (default `false`): while off, the subscriber queues nothing. It stays off until notification-service#16 (userId filtering) is deployed. Unit tests cover both states. (AC1)                                                                                            |
| FR12 | `user.account.password_reset` is produced from `PasswordResetConfirmedEvent` with `{code}` and no PII. (AC1, AC2)                                                                                                                                                                                                  |
| FR13 | `user.account.all_sessions_revoked` is suppressed when `revokedCount` is 0 and when the reason is `password_change`, which `user.account.password_changed` already covers. (AC1)                                                                                                                                   |
| FR14 | `BusEnvelope` refuses a record value (whole JSON) over 65536 bytes with `BusEnvelopeTooLargeException`. (AC2)                                                                                                                                                                                                      |
| FR15 | A fatal error of the idempotent producer throws `KafkaProducerFatalException` (a Messenger `StopWorkerException`), so Supervisor restarts the worker. (AC4)                                                                                                                                                        |

## Non-functional requirements

| Id   | Requirement                                                                                                                                                                                                                           |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| NFR1 | No PII beyond the owner's opaque user id leaves the service; logs never contain payloads.                                                                                                                                             |
| NFR2 | At-least-once delivery; a retry or redrive can write the same envelope twice and notification-service does not deduplicate, so clients deduplicate by `id` (AC3); the producer never writes an envelope that the consumer would drop. |
| NFR3 | No AWS dependency; configuration only by environment; the SASL password is never in `.env` or the image.                                                                                                                              |
| NFR4 | Hexagonal layering preserved (Domain framework-free, Deptrac clean); no new directory type; no protected configuration changed.                                                                                                       |
| NFR5 | 100 % line coverage, Infection MSI 100, PHP Insights src 100/97+/100/100, tests 100/95+/100/100, phpmd clean.                                                                                                                         |
| NFR6 | Request latency impact: one Redis `XADD` per notification, no broker call in the request.                                                                                                                                             |
| NFR7 | A rolling deployment is safe: `UserUpdatedEvent::fromPrimitives` treats a missing `fullNameChanged` as false.                                                                                                                         |

## Traceability

| Requirement | Tests                                                                                                                                                                              |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| FR1         | `AccountNotificationEventSubscriberTest`, `AccountNotificationEventSubscriberIntegrationTest`, `features/account_notifications.feature`                                            |
| FR2         | `UserUpdatedEventTest`, `PasswordChangedEventTest`, `UpdateUserCommandHandlerFullNameFlagTest`, `UserTest`, factory tests                                                          |
| FR3         | `BusEnvelopeTest`, `AccountNotificationContractTest`                                                                                                                               |
| FR4         | `AccountNotificationFactoryTest` (no e-mail, no name), `AccountNotificationContractTest`, Behat "no queued account notification should contain"                                    |
| FR5         | `AccountNotificationFactoryTest` (stable, distinct, golden id), integration replay test                                                                                            |
| FR6         | `AccountNotificationEventSubscriberTest::testAnUnavailableQueue...`, `ProductionMessengerTransportConfigTest`                                                                      |
| FR7         | `RdKafkaBusEnvelopePublisherTest`, `RdKafkaConfFactoryTest`, `PublishAccountNotificationMessageHandlerTest`, integration outage test, `RdKafkaBusEnvelopePublisherIntegrationTest` |
| FR8         | `ProductionMessengerTransportConfigTest`, `RdKafkaConfFactoryTest`, `docs/notification-events.md`                                                                                  |
| FR9, FR10   | `docker-compose.override.yml`, `workspace.dsl` (reviewed; no automated test)                                                                                                       |
