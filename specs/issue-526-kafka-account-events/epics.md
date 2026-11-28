# Epics and stories: account notification events

Predecessors: [`prd.md`](prd.md), [`architecture.md`](architecture.md). Dependent stories name their predecessor; the stories
were implemented in this order in one change.

## Epic 1: the notification events

### Story 1.1 (independent): domain events carry what the notification needs

`PasswordChangedEvent` gets `userId`; `UserUpdatedEvent` gets `fullNameChanged`; factories, `User::update` and
`UpdateUserCommandHandler` pass them; `ConfirmUserCommandHandler` and `PasswordResetConfirmationPublisher` pass `false`.
Done when: AC5 and FR2 tests pass, existing tests adjusted.

### Story 1.2 (independent): the envelope and its rules

`BusEnvelope`, `BusEnvelopePublisherInterface`. Done when: `BusEnvelopeTest` covers every rule and boundary of the parser.

### Story 1.3 (depends on 1.1, 1.2): map domain events to notifications

`AccountNotificationFactory` with the UUID v5 envelope id; `AccountNotificationContractTest`.
Done when: AC1 to AC3, AC6 hold for the seven types.

### Story 1.4 (depends on 1.3): queue with retries

`AccountNotificationEventSubscriber`, `PublishAccountNotificationMessage`, handler, Messenger transports, routing, Supervisor,
environment. Done when: AC4 holds against an unavailable queue and a failing worker (integration test).

## Epic 2: the Kafka producer

### Story 2.1 (depends on 1.2): the rdkafka publisher

`RdKafkaConfFactory`, `KafkaDeliveryReport`, `RdKafkaBusEnvelopePublisher`, exceptions, `services.yaml`, `Dockerfile`,
`composer.json`/lock, deptrac workflow. Done when: unit tests (mocked producer, real conf) and the broker integration test pass in CI.

### Story 2.2 (independent): local and CI broker

`kafka` compose service, `make start`. Done when: `RdKafkaBusEnvelopePublisherIntegrationTest` reads back what was published.

## Epic 3: proof, documentation, model

### Story 3.1 (depends on 1.4): Behat through REST and GraphQL

`features/account_notifications.feature`, `AccountNotificationContext`.

### Story 3.2 (independent): documentation and architecture model

`docs/notification-events.md`, `advanced-configuration.md`, `design-and-architecture.md`, `workspace.dsl`, these specs.

## Requirement to story

| Requirement | Stories  |
| ----------- | -------- |
| FR1         | 1.3, 1.4 |
| FR2         | 1.1      |
| FR3         | 1.2      |
| FR4, FR5    | 1.3      |
| FR6         | 1.4      |
| FR7         | 2.1      |
| FR8         | 1.4, 2.1 |
| FR9         | 2.2      |
| FR10        | 3.2      |
