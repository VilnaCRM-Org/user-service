# Architecture: account notification events

Predecessors: [`prd.md`](prd.md), [`research.md`](research.md).

## Flow

```text
command handler --publish--> InMemorySymfonyEventBus --> AccountNotificationEventSubscriber
                                                           | AccountNotificationFactory (domain event -> BusEnvelope)
                                                           v
                                        Messenger "notification-events" (Redis stream)   <- request ends here
                                                           |
                                    worker: PublishAccountNotificationMessageHandler
                                                           v
                                RdKafkaBusEnvelopePublisher --acks=all, idempotent--> Kafka topic "notifications"
                                                           v
                                                  notification-service
```

Failure handling: queue unavailable -> exception contained by `DefensiveEventSubscriberDecorator` (logged, `EventSubscriberFailures`);
broker unavailable -> handler throws -> Messenger retries (1 s, 4 s, 16 s, 64 s, 256 s, 300 s, 300 s, 300 s) -> `failed-notification-events`
(redrive with `messenger:failed:retry`).

## Event catalogue (proposal for notification-service#22 `event-types.yaml`)

| `type`                              | Source domain event                       | `data`                                                | Scope |
| ----------------------------------- | ----------------------------------------- | ----------------------------------------------------- | ----- |
| `user.account.password_changed`     | `PasswordChangedEvent`                    | `{code}`                                              | user  |
| `user.account.password_reset`       | `PasswordResetConfirmedEvent`             | `{code}`                                              | user  |
| `user.account.email_changed`        | `EmailChangedEvent`                       | `{code}`                                              | user  |
| `user.account.name_changed`         | `UserUpdatedEvent` with `fullNameChanged` | `{code}`                                              | user  |
| `user.account.two_factor_enabled`   | `TwoFactorEnabledEvent`                   | `{code}`                                              | user  |
| `user.account.two_factor_disabled`  | `TwoFactorDisabledEvent`                  | `{code}`                                              | user  |
| `user.account.all_sessions_revoked` | `AllSessionsRevokedEvent`                 | `{code, params: {reason: string, revokedCount: int}}` | user  |

Suppressed: `user.account.all_sessions_revoked` with `revokedCount` 0 or reason `password_change`.

`code` equals the type without the `user.account.` prefix and is the stable key the frontend localises. Additive-only evolution: new
parameters are added to `params`; a breaking change gets a new type name (`.v2`).

## Decisions

| Id  | Decision                                                                                                                                                                                  | Reason                                                                                                                                                                                                                        |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | Queue on Redis through Messenger; Kafka write in a worker.                                                                                                                                | Request never waits for the broker; reuses retry, failure transport and Supervisor; no AWS; swapping the transport DSN later (#536) needs no code change.                                                                     |
| D2  | `ext-rdkafka`, `Dockerfile` `install-php-extensions rdkafka`, `composer.json` `ext-rdkafka` plus `config.platform` override (like `ext-mongodb`) so host-only CI jobs install without it. | Maintained librdkafka binding with idempotence and delivery reports. The version is not pinned by checksum because the checksum cannot be computed offline: a follow-up for the maintainers.                                  |
| D3  | Envelope id = UUID v5(namespace `b73ffec5-4b35-42d6-af14-8d81d3085689`, `eventId                                                                                                          | type`).                                                                                                                                                                                                                       | Stable per domain event, unique per notification (event ids are shared inside one command), lowercase UUID. The namespace is configuration of `services.yaml` and a golden test; changing it would break deduplication. |
| D4  | `userId` is an envelope member and the record key; it is not repeated in `data`.                                                                                                          | #16 and #22; `data` stays valid when scoping is absent.                                                                                                                                                                       |
| D5  | `fullNameChanged` boolean on `UserUpdatedEvent` rather than a new event.                                                                                                                  | The issue offers both; one event keeps one domain fact and the handler already knows both initials values.                                                                                                                    |
| D6  | `userId` on `PasswordChangedEvent` (required key in `fromPrimitives`).                                                                                                                    | The audience cannot be derived otherwise; the event is only produced by `UpdateUserCommandHandler` and consumed in-process, so no stored payload exists.                                                                      |
| D7  | `BusEnvelope` validates what the consumer parser validates.                                                                                                                               | notification-service skips invalid records silently; failing early in the producer makes the error visible and retried or dead-lettered.                                                                                      |
| D8  | Integration tests use Redis (real transport in the test environment) and a recording publisher; the Kafka test uses the compose broker.                                                   | Behat runs in another process than the web server, so an in-memory transport cannot be asserted; Kafka itself is needed only for one test class.                                                                              |
| D9  | CI deptrac job installs `rdkafka` through setup-php.                                                                                                                                      | `deptrac.yaml` is protected and has no layer for `RdKafka`; Deptrac ignores the classes of a loaded extension. If maintainers prefer a layer, one `RdKafka` collector allowed from Infrastructure replaces the workflow line. |

## Layering

- Domain: `PasswordChangedEvent`, `UserUpdatedEvent`, factories (no framework types added).
- Application: `AccountNotificationEventSubscriber`, `AccountNotificationFactory`, `PublishAccountNotificationMessage`,
  `PublishAccountNotificationMessageHandler`, `BusEnvelope` (Shared DTO), `BusEnvelopePublisherInterface` (Shared port).
- Infrastructure: `RdKafkaBusEnvelopePublisher`, `KafkaDeliveryReport`, `Kafka*Exception`, `RdKafkaConfFactory`.
- Test support: `RecordingBusEnvelopePublisher` (bound in `services_test.yaml`).

## Configuration

See `docs/notification-events.md`. New: `KAFKA_BOOTSTRAP_SERVERS`, `KAFKA_NOTIFICATION_TOPIC`, `KAFKA_CLIENT_ID`,
`KAFKA_SECURITY_PROTOCOL`, `KAFKA_SASL_MECHANISM`, `KAFKA_SASL_USERNAME`, `KAFKA_SASL_PASSWORD`, `KAFKA_DELIVERY_TIMEOUT_MS`,
`NOTIFICATION_EVENTS_TRANSPORT_DSN`, `FAILED_NOTIFICATION_EVENTS_TRANSPORT_DSN`. The Supervisor command consumes
`notification-events` beside the existing transports. Schemathesis and load-test environments keep the transport in memory.

## Risks

| Risk                                                                                                 | Mitigation                                                                                                                               |
| ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Crash between the domain write and the queueing loses a notification.                                | Same window as all subscribers today; accepted until the outbox decision of #536.                                                        |
| Notification-service ignores `userId` until #16 ships, so events reach every subscriber of the type. | `data` is already free of PII; deploy with the types unregistered or the topic unread until #16 is live.                                 |
| Broker down longer than about 20 minutes.                                                            | Messages wait in `failed-notification-events`; documented redrive; the id keeps redriven messages idempotent.                            |
| `UserUpdatedEvent` fires for every update, `AllSessionsRevokedEvent` fires with `revokedCount` 0.    | Name flag suppresses unchanged updates; a zero count and a password-change revocation are suppressed.                                    |
| `rdkafka` build in the image or in setup-php fails.                                                  | Isolated to the Dockerfile line and one workflow line; CI is the first real build (Docker is unavailable where this change was written). |
