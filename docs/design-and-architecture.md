The User Service is architected around several foundational design principles, each contributing to the system's robustness, scalability, and maintainability. Below, we delve into how these principles are reflected in the codebase and folder structure.

## Domain-Driven Design (DDD)

DDD is an approach to software development that aims to align the implementation of complex systems with the domain they are intended to serve. It emphasizes collaboration between domain experts, software developers, and other stakeholders to iteratively refine the conceptual model of the domain and translate it into a well-designed software system.

### Dividing codebase into bounded contexts:

Dividing a codebase into bounded contexts allows for better organization and management of complexity in large systems. Each bounded context represents a specific area of the domain and encapsulates its models, language, and rules. This approach offers several benefits:

- **Clearer Understanding:** Bounded contexts provide clear boundaries for different parts of the system, making it easier for developers to understand and reason about each component independently.
- **Isolation of Complexity:** By isolating complexity within bounded contexts, changes and updates to one part of the system are less likely to have unintended consequences on other parts.
- **Scalability:** Bounded contexts can be developed, deployed, and scaled independently, allowing teams to work autonomously and efficiently.

Currently, we have 3 bounded contexts in User Service:

1. **Shared**: Provides foundational support across the service.
2. **OAuth**: Designed to manage OAuth entities and related processes.
3. **User**: Encompasses the user management system, including authentication and confirmation functionalities.

### Having a predictable structure for each bounded context:

In DDD, each bounded context typically follows a predictable structure consisting of three main layers: Domain, Application, and Infrastructure.

#### Domain Layer:

The Domain Layer encapsulates the core business logic and rules of the bounded context. It represents the heart of the application and contains domain entities, value objects, and aggregates. The purpose of the Domain Layer is to model and implement the concepts, behaviors, and relationships relevant to the specific domain it serves. By focusing on the domain logic, this layer ensures that the software system accurately reflects the problem domain and enforces the business rules effectively.

#### Application Layer:

The Application Layer sits between the Domain Layer and the external interfaces of the system. It orchestrates interactions between the domain objects and the outside world, handling requests, executing use cases, and coordinating the flow of data and control. Within the Application Layer, application services define the use cases and business workflows of the bounded context. These services coordinate the execution of domain logic by interacting with domain objects and enforcing business rules. By separating application-specific concerns from the domain logic, the Application Layer promotes maintainability, testability, and flexibility in the system.

#### Infrastructure Layer:

The Infrastructure Layer provides implementations for external concerns such as persistence, communication, and integration with external systems. It serves as the bridge between the application and the underlying infrastructure components, including databases, message queues, APIs, and third-party services. The Infrastructure Layer includes components such as repositories, data access objects, external service clients, and communication adapters. These components abstract away the details of interacting with external systems, allowing the application to focus on its core domain logic. By decoupling the application from its infrastructure dependencies, the Infrastructure Layer facilitates portability, scalability, and maintainability of the system.

By following this predictable structure for each bounded context, teams can maintain consistency and clarity throughout the codebase, making it easier to understand, modify, and extend the system over time.

## Hexagonal Architecture

Hexagonal Architecture, also known as Ports and Adapters Architecture, is a software design pattern that promotes loose coupling and separation of concerns in systems. In this architectural style, the core business logic of an application is encapsulated within the innermost layer, often referred to as the "hexagon" or "core." This core does not depend on any external systems or interfaces, making it highly testable and independent.

The key concept of Hexagonal Architecture is the distinction between the application's core business logic and its external interfaces, such as databases, user interfaces, or external services. These external interfaces are represented by ports, which define the contract or interface that the core logic interacts with. Adapters are then used to connect these ports to the external systems, translating between the core's interface and the specific technology used by the external system.

For User Service, it means, that the Domain layer in each bounded context, discussed above, stays independent from any external dependencies. For example, User Service can work with HTTP and GraphQL requests, but business logic stays the same, since it is encapsulated in the Domain layer, and does not depend on the type of request being made. Also, the way of storing data can be easily changed by introducing new Repositories in the Infrastructure layer, because the is no dependency on a specific way of saving data.

## Command Query Responsibility Segregation (CQRS)

CQRS is a design pattern that separates the responsibilities of handling commands (write operations) and queries (read operations) into distinct components. In a CQRS architecture, the system's data model is split into separate models optimized for reads and writes, allowing for more efficient data access and processing.

### How it's implemented

In User Service, CQRS allows us to encapsulate behavior and reuse it in different scenarios. Commands and Queries have all the needed data for instructions, that were encapsulated, to be completed. After being dispatched, they are automatically processed by corresponding handlers.

Commands are write-side requests and should not be used as mutable response containers. For example, user registration keeps `RegisterUserCommand` immutable, checks duplicates through an application query handler, and returns created-user data through an explicit command response DTO.

All interfaces related to Commands can be found in `Shared/Domain/Bus/Command`.

This is the list of currently available Commands, which can be found in `User/Application/Command` folder:

1. **ConfirmUserCommand**: Dispatched to confirm a user.
2. **RegisterUserCommand**: Dispatched to register a new user.
3. **RegisterUserBatchCommand**: Dispatched to register multiple users in batch. The batch is all-or-nothing, as far as a compensating delete allows: MongoDB runs without a replica set, so there are no transactions. Before it writes, `MongoDBUserRepository` reads which of the batch ids already exist. When a write fails, `MongoDBUserBatchRollback` deletes the users the batch has tried to write, except the ones that existed before, and the original error is rethrown (so `DuplicateEmailException` still surfaces). If the delete itself fails, that failure is logged with the original error class and the original error is still rethrown; the batch may then stay partially written.

   **Known limitation.** Without a replica set the compensating delete is not isolated from concurrent requests. A concurrent batch request that finds a user written by a batch that has not finished (the known-user path in `BatchUserRegistrationFactory`) can return that user as its own, and if the first batch then fails, its compensating delete removes the user. A full fix needs MongoDB transactions or equivalent isolation, such as a distributed lock or a pending-user marker; MongoDB transactions need a replica set.
4. **SendConfirmationEmailCommand**: Dispatched to send confirmation email.
5. **UpdateUserCommand**: Dispatched to update a user.
6. **RequestPasswordResetCommand**: Dispatched to request password reset.
7. **ConfirmPasswordResetCommand**: Dispatched to confirm password reset.
8. **SendPasswordResetEmailCommand**: Dispatched to send password reset email.

Also, you can find Handlers for these commands in `User/Application/CommandHandler`, and a Message Bus for them in `Shared/Infrastructure/Bus/Command`.

## Event-Driven Architecture

Event-driven architecture is a design pattern that emphasizes the use of events to trigger and communicate changes within a system. In an Event-Driven Architecture, components communicate asynchronously through the exchange of events, allowing for loosely coupled and scalable systems.

### How it's implemented

In User Service, we use Domain Events to have a flexible way to extend our system. Domain Events can be published from the Domain layer, or even from Command or Query handlers, and then consumed by any amount of Subscribers, which gives an opportunity to easily add new functionality.

All interfaces and Abstract classes related to Domain Events can be found in `Shared/Domain/Bus/Event`.

This is the list of currently available Domain Events, which can be found in `User/Domain/Event` folder:

1. **ConfirmationEmailSentEvent**: Published after the call of the `send()` function from the `ConfirmationEmail` aggregate.
2. **EmailChangedEvent**: Published after the user's email is changed.
3. **PasswordChangedEvent**: Published after the user's password is changed.
4. **PasswordResetEmailSentEvent**: Published after password reset email is sent.
5. **PasswordResetRequestedEvent**: Published after password reset is requested.
6. **PasswordResetConfirmedEvent**: Published after password reset is confirmed.
7. **UserConfirmedEvent**: Published after the user is confirmed.
8. **UserRegisteredEvent**: Published after the user is registered.

`UserUpdatedEvent` carries a `fullNameChanged` flag, and `PasswordChangedEvent` the `userId` of the owner. `AccountNotificationEventSubscriber` turns the password, e-mail, name, two-factor and session-revocation events into notification events for notification-service, queued on the `notification-events` Messenger transport and written to Kafka by a worker; see [Account Notification Events](notification-events.md).

Also, you can find Subscribers for these events in `src/User/Application/EventSubscriber`, and a Message Bus for them in `Shared/Infrastructure/Bus/Event`. The in-memory event bus wraps domain event subscribers with a defensive decorator so one subscriber failure is logged and measured without preventing remaining subscribers from handling the same event.

### Idempotent consumers

Delivery from every Messenger transport is at least once, so a message can reach a consumer again after a retry, a redelivery or a manual `messenger:failed:retry`. `IdempotentMessageMiddleware` (`Shared/Infrastructure/Bus/Middleware`) runs on the default bus and makes every consumer idempotent without a per-handler check. It delegates to `IdempotentMessageGuard` (`Shared/Application/Bus/Guard`), which keeps its state in the `ProcessedMessageRepositoryInterface` port, implemented by `MongoDBProcessedMessageRepository`.

**The key.** A message that implements `IdempotentMessageInterface` carries its own key: `eventClass:eventId` for a `DomainEventEnvelope` (one command handler publishes `UserConfirmedEvent` and `UserUpdatedEvent` with the same event id, so the id alone would drop the second event), the envelope id for a `PublishAccountNotificationMessage`, the user id for a `UserRegisteredMessage`. Any other message, such as the Symfony Mailer `SendEmailMessage`, gets an `IdempotencyStamp` with a random UUID when it is dispatched, and the stamp travels with every redelivery. A message without a key (queued before this change) is handled as before. The stored `_id` is the composite `messageType:messageKey`, where the message type is the message class.

**The claim.** The collection `processed_messages` holds one document per key: `_id`, `status` (`processing` or `done`), `token` (the unique id of the claim) and `expires_at`. The unique `_id` index is its only unique index, and a TTL index on `expires_at` (`expireAfterSeconds` 0) removes both stale leases and old `done` records.

1. A worker claims the key with one atomic `findOneAndUpdate` with `upsert: true`. Its filter is `{_id, status: processing, expires_at < now}` and its update sets `{status: processing, token: <new UUID>, expires_at: now + PROCESSED_MESSAGE_LEASE_SECONDS}`. When there is no record, the upsert inserts it and the worker owns the claim. When the record is `processing` and its lease has expired (the worker crashed), the update takes it over with the new worker's own token. When the record does not match, because its lease is active or it is `done`, the upsert tries to insert a duplicate `_id` and fails with a duplicate key error (`E11000`), which is the only error the claim handles. A single operation means that exactly one of two concurrent workers wins, and a TTL monitor that deletes an expired record at the same moment still leaves a clean claim.
2. If the key already exists and is `done`, the message is acknowledged without running its handler and an info line is logged.
3. If it is `processing` and its lease has not expired, another worker holds it and the guard reports the message as busy. A busy message is not failed, because a failure would spend the retry budget of its transport (`RedeliveryStamp`), and a message of the `insert-user-batch` transport, which has no failure transport, could then lose a registration after a later transient failure. Instead, the caller dispatches the message again with a `DelayStamp` of the lease length (built by `DelayedEnvelopeFactory`) and acknowledges the current delivery. `BusyMessageRescheduler` (`Shared/Application/Bus/Guard`) does the re-dispatch through the default bus (injected lazily, because `IdempotentMessageMiddleware` is part of that bus). `IdempotentMessageMiddleware` asks it to dispatch a new delayed envelope built from the message and only two stamps of the received envelope, `IdempotencyStamp` and `RedeliveryStamp`, so the key and the retry count are preserved and not incremented; other transport and delivery metadata of the received envelope is not carried over. `UserRegisteredBatchMessageHandler` asks it to dispatch `UserRegisteredMessage` again with the same delay; because a batch handler receives only the message and the acknowledger, the middleware remembers the `RedeliveryStamp` of a received self-guarded message in the rescheduler (keyed by the message object, which is the one the handler receives), and the rescheduler adds it to the re-dispatched message and then forgets it, so the retry count is preserved here too.
4. If it is `processing` and its lease has expired (the worker crashed), step 1 has already taken the claim over.
5. When the handler succeeds, the record becomes `done` (only if its token is still the worker's own) and `expires_at` moves to now + `PROCESSED_MESSAGE_TTL_SECONDS`. If completing fails, the failure is logged as a warning and the message is still acknowledged. The record then stays `processing` until its lease expires, after which a redelivery can take it over and repeat the side effect. Repeated completion failures can therefore cause repeated lease expiries, redeliveries and side effects, not just one repeat.
6. When the handler throws, the claim is released (the record is deleted only while it is `processing` and carries the worker's own token) and the original exception is rethrown, so Messenger retries the message according to the retry strategy of its transport (for example `max_retries: 3` with a 60 second delay that doubles on the domain-events transport, see `config/packages/messenger.yaml`). A failure to release is logged and the original exception is still rethrown; the lease expiry then frees the key.

**Fencing.** `claim` returns the token of the claim, and `complete` and `release` take it and match it in their filter (`_id`, `status: processing` and `token`). A slow worker whose lease expired and was taken over therefore cannot mark the new worker's claim `done` or delete it: its `complete` and `release` match nothing and are a no-op, and only the worker that holds the current token settles the claim.

A worker that crashes in the middle of a handler therefore never loses the message: it is redelivered, found busy until the lease expires, and then taken over. Choose a lease longer than the slowest handler, otherwise a second worker can take over a message that is still running.

**Lease limitation.** A worker that stalls past its lease (a paused process or a slow handler) can still run its handler while or after another worker takes the message over. The token fences only the claim record, not side effects that the stalled worker already started, so handlers must be idempotent beyond the lease. `UserRegisteredBatchMessageHandler` derives the id of the `UserRegisteredEvent` from the idempotency key of the message (a UUID v5 with a fixed namespace), so a second publication by a stale worker carries the same `eventId`. That stable id only helps consumers that de-duplicate by the `eventClass:eventId` key, that is, consumers that receive the event as a `DomainEventEnvelope` through the default bus, where `IdempotentMessageMiddleware` runs. `UserRegisteredEvent` does not take that path: `EventBusInterface` is bound to `InMemorySymfonyEventBus`, which calls the subscribers directly on its own bus and bypasses `IdempotentMessageMiddleware`. A stale worker can therefore run `UserRegisteredEventSubscriber` again and dispatch another confirmation-email command; this is tracked in issue #574. Even where the middleware runs, the `eventClass:eventId` key prevents repeat handling only while the `done` record of the consumer is retained (`PROCESSED_MESSAGE_TTL_SECONDS`); after the record expires and is deleted, a late duplicate is processed again.

`UserRegisteredMessage` is guarded by its own handler, `UserRegisteredBatchMessageHandler`, which acknowledges later (batch handling) and uses the same guard. A failure to record the completion is logged and does not nack the message, because a nack after the side effect would publish the event again.

## Observability

- Business metrics are emitted in AWS Embedded Metric Format (EMF) via `App\Shared\Application\Observability` value objects and the `AwsEmfBusinessMetricsEmitter` logger. Set the namespace with `AWS_EMF_NAMESPACE` (default `UserService/BusinessMetrics`).
- Logs are PII-free: call sites log the user id, never the e-mail, and `SensitiveDataRedactingLoggerPass` wraps the default logger and every Monolog channel logger (`request`, `security`, ...) in `SensitiveDataRedactingLogger`, so framework logs are redacted too; it redacts sensitive keys in the context, scrubs e-mail addresses (including internationalized domains and IP literals) from the message, every string value, every string key (collisions get `#2`, `#3`, ...) and every `Stringable` object (a string it cannot scrub becomes `[REDACTED_UNSCRUBBABLE]`, a throwing `jsonSerialize()` becomes the class name), and truncates nesting deeper than 9 levels. Monolog's `extra` is not processed; no Monolog processors are configured, so it stays empty. Production ships `info` and above to stdout. See [PII-free logging](security.md#pii-free-logging).
- HTTP responses publish endpoint-level metrics through `ApiEndpointBusinessMetricsSubscriber`, which records `EndpointInvocations` with `Endpoint` and `Operation` dimensions.
- User domain events emit User-specific metrics: `UsersRegistered` (registration), `UsersUpdated` (email/password changes), and `PasswordResetRequests` (reset flow entry). Metrics live in `User/Application/Metric/*` with dedicated subscribers under `User/Application/EventSubscriber/*MetricsSubscriber`.
- Failed account notification events wait in the `failed-notification-events` transport; the publish path is described in [Account Notification Events](notification-events.md).
- Domain-event infrastructure includes resilient async components (envelope, dispatcher, handler) and a defensive in-memory subscriber decorator. Subscriber failures are logged and emitted as `EventSubscriberFailures` metrics while event processing continues for remaining subscribers.

## Architecture Diagram

This is the architecture diagram of User Service. When running the service locally, you can view interactive diagrams at [http://localhost:8080/workspace/diagrams](http://localhost:8080/workspace/diagrams).

Also, check [this link](https://structurizr.com/) to learn about the tool we used to create this diagram.

![structurizr-1-Components_All (1)](https://github.com/VilnaCRM-Org/user-service/assets/81823080/e4feb1bc-5549-4bff-90d4-d898a6de2ca9)

[Here](https://github.com/CodelyTV/php-ddd-example) you can check another implementation of the principles mentioned above.

Learn more about [User Guide](user-guide.md)
