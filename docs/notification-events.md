# Account Notification Events

user-service **produces** account notification events for
[notification-service](https://github.com/VilnaCRM-Org/notification-service). notification-service
reads them from one Kafka topic and delivers them to the owner of the account. History, unread
counts and real-time delivery belong to notification-service; this service only publishes.

## What is published

One notification event per change, addressed to the owner of the account:

| Domain event                              | `type`                      | `data`                                                                                   |
| ----------------------------------------- | --------------------------- | ---------------------------------------------------------------------------------------- |
| `PasswordChangedEvent`                    | `user.password_changed`     | `{"code":"password_changed"}`                                                            |
| `EmailChangedEvent`                       | `user.email_changed`        | `{"code":"email_changed"}`                                                               |
| `UserUpdatedEvent` with `fullNameChanged` | `user.name_changed`         | `{"code":"name_changed"}`                                                                |
| `TwoFactorEnabledEvent`                   | `user.two_factor_enabled`   | `{"code":"two_factor_enabled"}`                                                          |
| `TwoFactorDisabledEvent`                  | `user.two_factor_disabled`  | `{"code":"two_factor_disabled"}`                                                         |
| `AllSessionsRevokedEvent`                 | `user.all_sessions_revoked` | `{"code":"all_sessions_revoked","params":{"reason":"password_change","revokedCount":2}}` |

`UserUpdatedEvent` is published on every update, and now says whether the full name (the `initials`
field) changed through `fullNameChanged`. Only a change produces `user.name_changed`; an update that
keeps the name produces nothing. `PasswordChangedEvent` now carries the `userId` of the owner.

## Envelope

The record value is the notification-service envelope, one JSON object:

```json
{
  "id": "ac8b66f4-5dbf-55b2-8737-023d990e827a",
  "type": "user.name_changed",
  "occurredAt": "2026-11-28T10:15:30Z",
  "userId": "0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55",
  "data": { "code": "name_changed" }
}
```

- `id`: a lowercase hyphenated UUID, and the deduplication key of notification-service. Several domain
  events of one command share one event id, so the envelope id is a UUID v5 of the domain event id
  and the notification type. The same domain event always produces the same envelope id, so a retry
  or a replay is a duplicate that the consumer drops.
- `type`: matches `^[a-z][a-z0-9]*([._-][a-z0-9]+)*$`, namespaced `user.`.
- `occurredAt`: the domain event time in UTC, `YYYY-MM-DDTHH:MM:SSZ`.
- `userId`: the optional scope member of notification-service#16 and #22. It carries the owner, so
  that a subscription for that user id receives the event.
- `data`: a stable type `code` and, when the type has any, its `params`. It never contains a
  password, token, recovery code, one-time code, **e-mail address** or name. `UserUpdatedEvent`
  carries `email` and `previousEmail`; they are never read.
- Record key: the owner's user id, so one user's events stay ordered per partition.
- Kafka settings: an idempotent producer with `acks=all`, as the producer contract asks.

The envelope rules are enforced in `App\Shared\Application\DTO\BusEnvelope`; a record that
notification-service would skip silently is refused before it is queued.

## How it is delivered

1. The domain event reaches `AccountNotificationEventSubscriber` through the in-memory event bus.
2. The subscriber queues a `PublishAccountNotificationMessage` on the Messenger transport
   `notification-events` (a Redis stream). Queueing takes milliseconds and does not depend on Kafka.
3. A Messenger worker (`messenger:consume ... notification-events`, started by Supervisor) calls
   `RdKafkaBusEnvelopePublisher`, which writes the envelope to Kafka and waits for the broker's
   acknowledgement.

A failed publish never fails the operation that caused it: the request only waits for step 2, and an
unavailable queue is caught by `DefensiveEventSubscriberDecorator`, which logs it and counts
`EventSubscriberFailures`. If step 3 fails, Messenger retries the message with backoff
(1 s, 4 s, 16 s, 64 s, then 5 min up to 8 retries, about 20 minutes) and then moves it to the
`failed-notification-events` transport.

Delivery is at least once. A retry after a late acknowledgement can write the record twice; both
records carry the same envelope `id`, and notification-service deduplicates by it (its ADR 0017).

### Redrive of failed notifications

Messages that exhausted their retries wait in `failed-notification-events`. After the broker is
healthy again:

```bash
php bin/console messenger:failed:show --transport=failed-notification-events
php bin/console messenger:failed:retry --transport=failed-notification-events --force
```

A redriven message keeps its envelope id, so a notification that was in fact delivered is not shown
twice.

## Configuration (Kubernetes and local)

All settings come from the environment; nothing is AWS specific. `.env` holds the local defaults, and
the cluster supplies the production values (the SASL password from a Secret, never from the image).

| Variable                                      | Meaning                                                                         | Default                                         |
| --------------------------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------------- |
| `KAFKA_BOOTSTRAP_SERVERS`                     | Comma-separated `host:port` brokers                                             | `kafka:9092`                                    |
| `KAFKA_NOTIFICATION_TOPIC`                    | The single topic notification-service reads (its `KAFKA_TOPIC`)                 | `notifications`                                 |
| `KAFKA_CLIENT_ID`                             | Client id of the producer                                                       | `user-service`                                  |
| `KAFKA_SECURITY_PROTOCOL`                     | `plaintext`, `ssl`, `sasl_plaintext` or `sasl_ssl`                              | `plaintext`                                     |
| `KAFKA_SASL_MECHANISM`                        | `PLAIN`, `SCRAM-SHA-256` or `SCRAM-SHA-512`; read only with a `sasl_*` protocol | empty                                           |
| `KAFKA_SASL_USERNAME` / `KAFKA_SASL_PASSWORD` | SASL credentials; read only with a `sasl_*` protocol                            | empty                                           |
| `KAFKA_DELIVERY_TIMEOUT_MS`                   | How long the broker may take to acknowledge a record before the attempt fails   | `5000`                                          |
| `NOTIFICATION_EVENTS_TRANSPORT_DSN`           | Messenger transport that relays the events to the worker                        | `redis://redis:6379/notification-events`        |
| `FAILED_NOTIFICATION_EVENTS_TRANSPORT_DSN`    | Messenger failure transport                                                     | `redis://redis:6379/failed-notification-events` |

The topic must already exist with exactly one partition: notification-service never creates it and
refuses to read a topic with several partitions. The local `kafka` compose service creates topics on
first use with one partition.

The PHP client is `ext-rdkafka`, installed in the image (`install-php-extensions rdkafka`) and
declared in `composer.json`. It wraps librdkafka, which the Kafka community and Confluent maintain,
and exposes the idempotent producer and the delivery reports this design needs; the pure PHP clients
have neither a comparable maintenance record nor idempotence.

## Local development and tests

- `make start` starts a single-node Kafka (`kafka` service of `docker-compose.override.yml`). Read
  what was published with
  `docker compose exec kafka /opt/kafka/bin/kafka-console-consumer.sh --bootstrap-server localhost:9092 --topic notifications --from-beginning`.
- The unit tests cover the mapping, the envelope rules and the contract of notification-service
  (`AccountNotificationContractTest`), the retry behaviour of the handler, and the Kafka publisher
  with a mocked producer.
- The integration tests drive `UpdateUserCommandHandler` against the real queue and check the queued
  notifications, then run the worker handler against a recording publisher
  (`RecordingBusEnvelopePublisher`), including a simulated broker outage and a replay.
  `RdKafkaBusEnvelopePublisherIntegrationTest` writes to the real broker and reads the record back.
- Behat (`features/account_notifications.feature`) proves through REST and GraphQL that an update
  queues one notification per change, addressed to the owner, without the e-mail address.

## Open points with notification-service

- Its registry of event types (notification-service#22) must list the six `user.*` types and their
  `userId` scope; scoped delivery by `userId` is notification-service#16.
- `user.two_factor_enabled` and `user.all_sessions_revoked` are also the names of two internal domain
  events (with an e-mail address in the first). When #536 puts the domain events on the company bus
  they must not use these type names with the unscrubbed body.
