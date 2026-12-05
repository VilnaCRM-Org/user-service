# Account Notification Events

user-service **produces** account notification events for
[notification-service](https://github.com/VilnaCRM-Org/notification-service). notification-service
reads them from one Kafka topic and delivers them to the owner of the account. History, unread
counts and real-time delivery belong to notification-service; this service only publishes.

> **Kill switch: keep it off for now.** `ACCOUNT_NOTIFICATIONS_ENABLED` defaults to `false` and the
> subscriber then queues nothing. notification-service ignores `userId` until its issue
> [#16](https://github.com/VilnaCRM-Org/notification-service/issues/16) ships, so with the switch on
> every `user.account.*` subscriber would receive every user's notifications. Turn it on only after #16 is
> deployed.

## What is published

One notification event per change, addressed to the owner of the account:

| Domain event                              | `type`                              | `data`                                                                                  |
| ----------------------------------------- | ----------------------------------- | --------------------------------------------------------------------------------------- |
| `PasswordChangedEvent`                    | `user.account.password_changed`     | `{"code":"password_changed"}`                                                           |
| `PasswordResetConfirmedEvent`             | `user.account.password_reset`       | `{"code":"password_reset"}`                                                             |
| `EmailChangedEvent`                       | `user.account.email_changed`        | `{"code":"email_changed"}`                                                              |
| `UserUpdatedEvent` with `fullNameChanged` | `user.account.name_changed`         | `{"code":"name_changed"}`                                                               |
| `TwoFactorEnabledEvent`                   | `user.account.two_factor_enabled`   | `{"code":"two_factor_enabled"}`                                                         |
| `TwoFactorDisabledEvent`                  | `user.account.two_factor_disabled`  | `{"code":"two_factor_disabled"}`                                                        |
| `AllSessionsRevokedEvent`                 | `user.account.all_sessions_revoked` | `{"code":"all_sessions_revoked","params":{"reason":"user_initiated","revokedCount":2}}` |

`UserUpdatedEvent` is published on every update, and now says whether the full name (the `initials`
field) changed through `fullNameChanged`. Only a change produces `user.account.name_changed`; an update that
keeps the name produces nothing. `PasswordChangedEvent` now carries the `userId` of the owner; an
event serialized before this change has none, is read with a null owner and produces nothing.

`user.account.password_reset` tells the owner that the password was reset through the recovery link, the
signal that matters most if the reset was not theirs.

`user.account.all_sessions_revoked` is suppressed when `revokedCount` is 0 (nothing was revoked) and when the
reason is `password_change`: the revocation is a side effect of the password change, which
`user.account.password_changed` already reports. Other reasons (for example `user_initiated`,
`two_factor_enabled`, `password_reset`, `email_change`) are published with their `reason` and
`revokedCount`.

## Envelope

The record value is the notification-service envelope, one JSON object:

```json
{
  "id": "ac8b66f4-5dbf-55b2-8737-023d990e827a",
  "type": "user.account.name_changed",
  "occurredAt": "2026-11-28T10:15:30Z",
  "userId": "0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55",
  "data": { "code": "name_changed" }
}
```

- `id`: a lowercase hyphenated UUID. Several domain events of one command share one event id, so the
  envelope id is a UUID v5 of the domain event id and the notification type. The same domain event
  always produces the same envelope id, so a retry or a redrive is recognisable as a duplicate.
  notification-service does **not** deduplicate: clients must dedupe by envelope `id` (see
  [Delivery guarantees](#delivery-guarantees)).
- `type`: matches `^[a-z][a-z0-9]*([._-][a-z0-9]+)*$`, namespaced `user.account.`.
- `occurredAt`: the domain event time in UTC, `YYYY-MM-DDTHH:MM:SSZ`.
- `userId`: the optional scope member of notification-service#16 and #22. It carries the owner, so
  that a subscription for that user id receives the event. notification-service ignores it until its
  issue #16 ships, which is why the kill switch exists.
- `data`: a stable type `code` and, when the type has any, its `params`. It never contains a
  password, token, recovery code, one-time code, **e-mail address** or name. `UserUpdatedEvent`
  carries `email` and `previousEmail`; they are never read.
- Record key: the owner's user id. It does not give any ordering guarantee (see below).
- Kafka settings: an idempotent producer with `acks=all`, as the producer contract asks.

The envelope rules are enforced in `App\Shared\Application\DTO\BusEnvelope`; a record that
notification-service would skip silently is refused before it is queued. The 64 KiB (65536 bytes)
limit on the whole JSON record value is not checked at enqueue time: a larger record is queued, and
`BusEnvelopeEncoder` raises `BusEnvelopeTooLargeException` in the worker when it publishes the record,
so operators look for that failure in the worker and in `failed-notification-events`.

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

### Delivery guarantees

- **At-most-once at enqueue.** The domain event is handled after the change is saved, and only then
  is the message queued. If the process dies between the save and the enqueue, the notification is
  lost and nothing records it: no log line and no metric. If the Redis queue is unavailable, the
  notification is lost too, but `DefensiveEventSubscriberDecorator` logs that failure and counts
  `EventSubscriberFailures`. Closing that gap needs an outbox, tracked in
  [#536](https://github.com/VilnaCRM-Org/user-service/issues/536).
- **At-least-once from the queue to Kafka, with a consumer-side guard.** The worker drops a
  redelivered `PublishAccountNotificationMessage` whose envelope `id` was already published
  (`IdempotentMessageMiddleware`, see [Idempotent consumers](design-and-architecture.md#idempotent-consumers)).
  A worker that is killed after the Kafka write but before the key is recorded, or two workers that
  handle the message at once, can still write the record twice; both records carry the same envelope `id`.
- **No deduplication in notification-service.** Clients must dedupe by envelope `id`, for at least
  the retry window (about 21 minutes: 8 retries from 1 s to 5 min) plus any manual redrive of the
  failure transport.
- **No ordering guarantee.** The topic has one partition, but notification-service consumes it with
  10 workers and retries reorder records, so clients must sort by `occurredAt`.
- A fatal error of the idempotent producer stops the worker (`KafkaProducerFatalException`, a
  Messenger `StopWorkerException`); Supervisor restarts it with a fresh producer.

### Redrive of failed notifications

Messages that exhausted their retries wait in `failed-notification-events`. After the broker is
healthy again, and only once notification-service#16's user filtering is deployed and verified
(`messenger:failed:retry` runs its own worker, so it publishes to Kafka even with the Supervisor
program stopped and `ACCOUNT_NOTIFICATIONS_ENABLED=false`):

```bash
php bin/console messenger:failed:show --transport=failed-notification-events
php bin/console messenger:failed:retry --transport=failed-notification-events --force
```

A redriven message keeps its envelope id, so a client that dedupes by it does not show a delivered
notification twice. notification-service itself does not deduplicate.

## Configuration (Kubernetes and local)

All settings come from the environment; nothing is AWS specific. `.env` holds the local defaults, and
the cluster supplies the production values (the SASL password from a Secret, never from the image).

| Variable                                      | Meaning                                                                         | Default                                         |
| --------------------------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------------- |
| `ACCOUNT_NOTIFICATIONS_ENABLED`               | Kill switch: `false` queues nothing. Keep `false` until notification-service#16 | `false` (`true` in `.env.test`)                 |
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

- `make start` starts a single-node Kafka (`kafka` service of `docker-compose.yml`, also defined in `docker-compose.load-tests.yml`, so the memory, schemathesis and load stacks get it too). Read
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

- Prerequisite: filtering by `userId` (notification-service#16) must be deployed before the kill
  switch is turned on.
- The seven `user.account.*` types are registered in notification-service
  `docs/event-types.json` (owner `user-service`, scope `user`), under the producer contract
  `docs/producer-contract.md` (notification-service#22, PR #35, with the conformance kit in
  `docs/conformance/`; the same directory holds a copy of `invalid-envelopes.json`). `tests/Unit/User/Application/Factory/Stub/event-types.json` is a copy of
  that registry; keep it in step with it.
- Operations: the topic with one partition and the producer's ACL (write on the topic, idempotent
  write) must exist before the switch is turned on.
- The `user.account.*` family is reserved for these notifications. Two internal domain events are
  named `user.two_factor_enabled` and `user.all_sessions_revoked`; when #536 puts domain events on
  the company bus they keep names outside `user.account.*` (for example `user.domain.<event>`) and
  their own registry entry.
