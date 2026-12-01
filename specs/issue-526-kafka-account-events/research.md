# Research: account notification events on the company Kafka bus (issue #526)

Sources: issue #526 (body and three comments), the code of this repository at `origin/main`
(`a95c1e85`), the local clone of notification-service at `69f7556` (`docs/streaming-protocol.md`,
`docs/environment.md`, ADRs 0013, 0015, 0017, `crates/notification/event-stream/application/src/envelope.rs`),
and the issues notification-service#16, #22, user-service#536.

## 1. What notification-service reads today

| Topic                  | Finding                                                                                                                                                                              | Source                                                        |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------- |
| Transport              | One Kafka topic, `KAFKA_TOPIC`, default `notifications`, exactly one partition; the service never creates it and stays `starting` until the topic has one partition. SQS is removed. | ADR 0013, 0015, 0023; `docs/environment.md`                   |
| Record value           | One JSON object with `id`, `type`, `occurredAt`, `data`; other members are ignored; no duplicate member names; at most `EVENT_MAX_DATA_BYTES` (64 KiB).                              | `envelope.rs`, `streaming-protocol.md`                        |
| `id`                   | A UUID in the 36-character hyphenated form, written in lower case; the deduplication key of the clients.                                                                             | `streaming-protocol.md`                                       |
| `type`                 | `^[a-z][a-z0-9]*([._-][a-z0-9]+)*$`, 1 to 128 characters.                                                                                                                            | same                                                          |
| `occurredAt`           | RFC 3339 in UTC (`Z` or `+00:00`), 1970 to 9999.                                                                                                                                     | `envelope.rs`                                                 |
| Record key and headers | Never forwarded to clients.                                                                                                                                                          | `streaming-protocol.md`                                       |
| Delivery               | At least once; the service does not deduplicate, the client does, by envelope `id`. A producer retry (an outbox relay after an outage, for example) is expected.                     | ADR 0017                                                      |
| Invalid record         | Skipped silently by every node (a gap in the ids), only a log line.                                                                                                                  | `envelope.rs`                                                 |
| Privacy today          | "No subscriber authorization": every subscriber of a type receives the whole `data`; producers must write only data safe for every client.                                           | `streaming-protocol.md` section "No subscriber authorization" |

## 2. What is not in the contract yet (gaps)

1. **Audience.** Today there is no per-user delivery. notification-service#16 (open, Backlog) adds optional
   envelope members `userId` and `projectId`, and subscriptions scoped by user id and project id; the gateway
   and IAM authorize who may subscribe for which user. The members are specified as "defined in the producer
   contract, #22", which is not written. Until #16 ships, `userId` is ignored and an event reaches every
   subscriber of its type; `data` must therefore already be safe for everyone, which is why it carries no
   e-mail address, name or secret.
2. **Registry of event types and conformance samples** (notification-service#22, open): no `docs/producer-contract.md`,
   no `event-types.yaml`, no JSON Schema yet. There is no schema file for this repository to validate against;
   the contract test of this change therefore encodes the parser rules of `envelope.rs` and the members of #16/#22
   (`AccountNotificationContractTest`).
3. **Type names and `data` shape** of the six account notifications are not agreed ("to agree with
   notification-service" in the issue). This change proposes them (see `architecture.md`, "Event catalogue").
4. **Kafka client settings** for producers (`acks=all`, idempotence, short transaction timeout) are named in #22 only.
5. **Authentication** (SASL/TLS) of the company bus is undecided (#536); the producer supports the four
   security protocols of notification-service's own settings.

## 3. State of user-service

- Domain events are published by command handlers to `InMemorySymfonyEventBus`; subscribers run in the request
  and are wrapped by `DefensiveEventSubscriberDecorator`, which logs and counts a failure instead of raising it.
- `config/packages/messenger.yaml` has five SQS transports. #536 will replace SQS; it is not done. This change
  therefore must not depend on SQS and must not wait for the bus work.
- No outbox exists. `ext-rdkafka` is neither installed (Dockerfile) nor required (composer); the vendored
  Psalm ships a stub for it.
- All events of one command share one `eventId` (`UpdateUserCommandHandler` generates it once).
  `core-service` builds ids as prefix plus hex, which the bus rejects (#526 comment 3); here ids are Symfony UUIDs.
- `PasswordChangedEvent` has no `userId` (only `email`); `UserUpdatedEvent` carries `email` and `previousEmail`
  and does not say whether the full name (`initials`) changed.
- Quality gates: Deptrac with `--fail-on-uncovered` and no layer for vendor namespace `RdKafka` (protected file).

## 4. Options considered for reliable delivery

| Option                                                                                   | Verdict                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Publish to Kafka synchronously inside the subscriber                                     | Rejected: couples request latency and success to the broker; a failure would lose the notification.                                                                                                                                                                                                                                                                                                                                                                                             |
| Transactional outbox in MongoDB                                                          | Rejected for now: needs a relay process and a new collection, and Mongo transactions are not used elsewhere. The relay would duplicate what Messenger already offers.                                                                                                                                                                                                                                                                                                                           |
| Messenger Kafka transport package                                                        | Rejected: no maintained Symfony bridge exists for 7.4; community packages are thin and unpinned.                                                                                                                                                                                                                                                                                                                                                                                                |
| **Queue on a Redis stream with Messenger, then write to Kafka in a worker with retries** | Chosen. Redis is already in the stack and not AWS; queueing is fast; Messenger gives bounded retries with backoff and a failure transport; the Kafka write is not deduplicated per envelope id: Messenger redelivery after a late acknowledgement can publish the same envelope twice, so clients deduplicate by envelope id. A crash between the domain write and the queueing can still lose a notification (the same window as every subscriber today); the outbox decision stays with #536. |
| Kafka client                                                                             | `ext-rdkafka` (librdkafka). Idempotent producer, delivery reports, SASL/TLS. Pure PHP clients lack idempotence and a comparable maintenance record. Cost: a PECL extension in the image.                                                                                                                                                                                                                                                                                                        |

## 5. Notification-service memory notes used

- Subscriptions are scoped by the user id and/or project id that the frontend passes; the API gateway with IAM authorizes; notification-service
  filters by scope. So the producer's job is to put the owner in the envelope scope member and keep `data` free of anything that is not safe if scope filtering is absent.
- notification-service runs on Kubernetes without AWS: all configuration is environment based and nothing here uses an AWS service.
