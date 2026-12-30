# Architecture overview

This document describes how the service is built, why the code is arranged the way it is, and which assumptions about the deployment the design relies on. It is written for a reviewer who has not read the planning bundle. The reasons behind each structural choice are in the [decision records](adr/README.md); the C4 model of the system is in [`workspace.dsl`](../workspace.dsl) at the repository root and is served by the Structurizr viewer of the development environment on `http://localhost:8080`.

## What the service is

One Rust service binary, `service`, that is the VilnaCRM user service: accounts, sessions, two-factor authentication, passkeys, social sign-in, avatars, password reset, e-mail change and the OAuth 2 server. It replaces the PHP service and runs on the k3s stack: PostgreSQL (CloudNativePG) behind PgBouncer, Valkey, Kafka with a transactional outbox, SMTP, Cloudflare R2 through `object_store`, GO Feature Flag, Helm, Argo Rollouts and cosign-signed GHCR images. It serves REST under `/api` with a code-first OpenAPI 3.1.0 document, a GraphQL endpoint at `/api/graphql`, a readiness probe at `GET /api/health`, a liveness probe at `GET /ping` and problem documents (RFC 9457) for every error.  The binary also runs the background roles of the same image: `outbox-relay`, `mail-relay`, `consume`, `reap` and `migrate`.

## Layers

Every bounded context is split into three layers, each its own crate. Cargo enforces the direction of the dependencies, because a crate can only use what its manifest lists, and `cargo xtask arch` enforces the rest ([ADR 0001](adr/0001-workspace-and-layers.md), [ADR 0002](adr/0002-architecture-gate.md)).

| Layer | What belongs in it | May depend on |
| --- | --- | --- |
| Domain | Aggregates, value objects, domain events, domain errors, repository ports and every other port that an adapter implements (`Cache`, `Clock`, `UuidGenerator`, the three bus ports, `HealthProbe`). No framework. Only `thiserror`, `uuid` and `async-trait` are allowed from outside the workspace. | Domain crates only |
| Application | Use cases (commands, queries, handlers, event subscribers, application errors) and the API-facing adapters (HTTP handlers, request and response types, OpenAPI annotations, GraphQL types and resolvers). The use-case modules do not import `axum`, `utoipa` or `async-graphql`; the `http` and `graphql` modules do. | Domain and Application crates |
| Infrastructure | Driven adapters: SQL and row mapping, the in-process buses, the Valkey store, the Kafka client, the clock, the UUID generator, the health probes. | Domain and Infrastructure crates |

Application and Infrastructure never depend on each other. A handler therefore cannot run SQL, and an adapter cannot call a use case. Only the composition root, the `service` crate, depends on all three layers and is where adapters meet use cases (`service::bootstrap::Adapters`).

## Crates and bounded contexts

The workspace has sixteen crates: twelve layer crates (four bounded contexts times three layers), the composition root `service` (a library plus the binary), the test-double crate `test-support`, the Gherkin suite `e2e-tests` and the tooling crate `xtask`. Every crate except the last three is a component of `workspace.dsl`.

| Bounded context | Purpose | Crates |
| --- | --- | --- |
| `shared` | The shared kernel: aggregate root, domain event, bus ports and their in-process adapters, technical ports and adapters, the problem type and the problem-aware extractors | `shared-domain`, `shared-application`, `shared-infrastructure` |
| `health-check` | The readiness check: the probe port, the orchestration of the probes, and the PostgreSQL, Valkey and key material probes | `health-check-domain`, `health-check-application`, `health-check-infrastructure` |
| `user` | Users, credentials, sessions, two-factor authentication, passkeys, social sign-in, avatars, password reset and e-mail change | `user-domain`, `user-application`, `user-infrastructure` |
| `oauth` | The OAuth 2 server: clients, access tokens, authorisation codes and refresh tokens | `oauth-domain`, `oauth-application`, `oauth-infrastructure` |

A crate belongs to the context named by the text its layer pattern matches in `architecture.toml` (`user-domain` belongs to `user`). A context may use itself and the shared kernel and nothing else, so adding a context changes no rule file. `cargo xtask new-context <group> <context>` creates the three crates and registers them in the workspace. The layer crates live at `crates/<group>/<context>/<layer>`; the shared kernel lives at `crates/shared/<layer>`; `service` is at `crates/service`, `test-support` at `tests/support/`, `e2e-tests` at `tests/e2e/` and `xtask` at `xtask/`.

## Request flow

A request to the REST API passes through these steps, from the socket to the database and back.

1. The router assembled by `service::http::router::assemble` receives it. Eight layers wrap every route, outermost first: sanitising of an inbound `x-request-id`, generation of the id, echo of the id on the response, the four security headers, the request span and access log, the panic catcher, the request time budget and the body limit. Because these wrap the fallbacks too, a 404, a 405, a timeout and a panic all carry the request id and the security headers and are logged.
2. The route matches a handler in the `http` module of an Application crate. The problem-aware extractors parse the path, query and JSON body and validate them. A request that cannot be parsed or validated is answered here with a problem document.
3. The handler builds a command or a query with a UUID that it generated through the `UuidGenerator` port, and dispatches it through the command bus or the query bus. The buses are ports defined in the shared Domain crate and implemented in memory in the shared Infrastructure crate. Handlers are registered explicitly in `service::bootstrap`. The health endpoint is the one handler that calls its service directly, so that a health check never depends on bus registration.
4. The use-case handler works on the aggregate and talks to the repository port. The PostgreSQL adapter in an Infrastructure crate implements the port with one checked SQL statement per method. A command changes one aggregate and returns no data.
5. After a successful save the handler publishes the domain events on the event bus. Subscribers run synchronously, in registration order, and a failing subscriber does not stop the others.
6. The handler maps the result to a response. The GraphQL route follows the same path through the same commands and queries.

The OpenAPI document and the GraphQL schema are built from the same route and type definitions that serve traffic, without any adapter, so both can be exported with no environment, database or network ([ADR 0007](adr/0007-api-contracts.md)).

## Error model

Errors have four levels, and each level converts to the next in exactly one place ([ADR 0003](adr/0003-error-model.md)):

- Domain errors are `thiserror` enums per concept and know nothing about HTTP.
- Application errors are one enum per bounded context and are the error type of that context's commands and queries.
- Bus errors wrap the application error, or report a missing handler.
- The problem is the HTTP representation: `application/problem+json` with `type`, `title`, `status` and, where it helps, `detail` and an extension member. Every 5xx problem is created in one function that logs the error chain once and returns a body without internal detail.

One table fixes the status codes (400, 404, 405, 413, 415, 422, 500 and 503) and the two problem types that carry extension members: a validation failure lists its `violations`, and a failed health check lists its `failures`. GraphQL operation errors are not problem documents; they are returned in `errors[]` with a stable `extensions.code`.

## Operational assumptions

The design relies on the following assumptions about how the service is run. They are properties of the service, not options.

- **No session or per-client state.** The service keeps no session and no per-client state between requests. Any instance can answer any request, and a resource created through one instance can be read through another. A test reads a resource through an application instance other than the one that created it.
- **PostgreSQL is the only source of truth.** Valkey holds only data that PostgreSQL can rebuild (read cache, rate limits, lockout counters) behind the key-value port. A read that finds the store down falls back to PostgreSQL, so an instance restart or a cold cache changes no answer. While Valkey does not answer, a circuit breaker sends the rate limits, the lockouts and the social states to a standby in PostgreSQL ([ADR 0014](adr/0014-database-standby-for-valkey.md)).
- **Domain-event delivery is at least once.** An event is written to the `outbox_messages` table in the transaction of the change that raised it (`shared_infrastructure::persistence::outbox::append`), and `service outbox-relay` publishes the rows to Kafka with an idempotent producer and `acks=all` under a **leased claim** ([ADR 0013](adr/0013-leased-claim-outbox-relay.md)): a short statement claims a batch (`claim_token`, `claimed_until`), the relay publishes with no transaction and no pooled connection open, and a second short statement marks only the rows that still carry its token, so a broker stall never holds a row lock or the `xmin` horizon, several relays never publish the same row within a lease and the rows of one key leave in order. Rows stay pending while the broker is down and `service replay-outbox --from --to` publishes published rows again. Consumers (`service consume`) deduplicate on `(event_id, event_type)` through the table `processed_messages`, retry through `<topic>.retry` and park what cannot be applied in `<topic>.dlq`; see [operations](operations.md).
- **A proxy or load balancer sits in front of the service.** The service speaks plain HTTP. A proxy or load balancer terminates TLS, adds `Strict-Transport-Security` and cross-origin headers where needed, and limits header-read time and the number of connections, because the server has no header-read timeout and no connection limit of its own. Per-request time and body size are limited by the service itself.
- **Shutdown is bounded.** On SIGTERM or SIGINT the service stops accepting connections and drains in-flight requests for at most `SHUTDOWN_GRACE_PERIOD`. It exits with status 0 when all finished and with status 1 when the period ended with a request still open, so a cut request is visible to the platform.
- **Start-up does not wait for dependencies.** The database pool is lazy, so `serve` starts and answers `/ping` while the database is down, and `/api/health` reports the failing dependency. Migrations are a separate step, never run by `serve`.

## Deployment on k3s

The service is one image with several roles, started through subcommands of the same binary (`serve`, `outbox-relay`, `mail-relay`, `consume`, `reap`, `migrate`). The Helm chart in `deploy/chart/` runs the web role as an Argo Rollouts canary, the relays and the consumer as Deployments, `migrate` as a pre-sync job and `reap` as a cron job. The image is built by `make build-prod-image`, published to GHCR and signed with cosign.

| Dependency | Kind | Used for |
| --- | --- | --- |
| PostgreSQL (CloudNativePG) through PgBouncer | required | the only source of truth; the pool keeps a statement cache (`DATABASE_STATEMENT_CACHE_CAPACITY`, default 100) that is safe in transaction mode because PgBouncer 1.21 or later tracks prepared statements (`max_prepared_statements` at least the capacity; `0` is refused behind the pooler, where unnamed statements fail with 08P01 and 26000) |
| Valkey | optional at runtime | cache, sign-in lockout counters and rate-limit fallbacks; the API gateway owns rate limiting |
| Kafka | required by the relay and the consumer | `user.events.v1`, its retry and dead-letter topics and the notifications topic, fed from the outbox |
| SMTP | required by `mail-relay` | confirmation, password-reset and e-mail-change messages |
| Cloudflare R2 through `object_store` | required for avatars | avatar images; a local filesystem driver serves development |
| GO Feature Flag through OpenFeature | optional | feature flags with local defaults when the relay is down |

[`workspace.dsl`](../workspace.dsl) models every one of these as a container or an external system, and `make validate-architecture-model` keeps its components equal to the crates.

## Quality gates and the decision records

The architecture is held in place by gates that fail: layer and context isolation, a lint policy with complexity limits, 100% line and function coverage, mutation testing, contract snapshots and a protected-configuration guard. Run them together with `make ci-full` (`make ci` is the fast local subset); the verification section of `AGENTS.md` lists them in order, and [`docs/make-targets.md`](make-targets.md) describes each one. The decisions behind the structure are written down as thirteen records, indexed in the [decision record index](adr/README.md).
