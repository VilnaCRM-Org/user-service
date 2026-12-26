# 0006. Health and liveness

Planning decisions: AD-11 (health check orchestration), AD-12 (liveness).

Amended 2026-12-26: the Kubernetes startup and liveness probes ask `GET /healthz` on the management listener, which answers like `/ping` and has no connection limit, so that an API listener at `HTTP_MAX_CONNECTIONS` does not get its pod restarted. Readiness stays on the API listener, and the container healthcheck still requests `/ping`.

Amended 2026-12-20: the dependency list (four variants) and the broker probe (Kafka metadata) now describe the Rust service.

Amended 2026-12-26: readiness no longer asks the message broker (owner decision); the outbox relay proves the broker at its start instead.

## Context

Platforms need two different answers: whether the process should be restarted, and whether it can serve traffic. Mixing them restarts healthy processes during a dependency outage. The wire contract of the PHP template is `GET /api/health` with 204 or 500 and `GET /ping` with `pong`.

## Decision

Liveness is `GET /ping`: status 200, `text/plain`, body `pong`. It is registered outside `/api` and outside the OpenAPI router and touches no dependency. The container healthcheck runs `service healthcheck`, which requests `/ping`, so a dependency outage never restarts a healthy process.

Readiness is `GET /api/health`. The port is `HealthProbe` and `Dependency` has four variants with wire identifiers `database`, `cache`, `message_broker` and `key_material`; the web process registers no probe for `message_broker`. `HealthService::check` runs all probes concurrently, each under `HEALTH_PROBE_TIMEOUT`, and collects every failure in registration order. With no failure the answer is 204 with an empty body; otherwise it is a 500 problem of type `/problems/dependency-unavailable` whose detail joins the fixed failure messages with a semicolon and a space and whose `failures` lists each dependency. The cause is logged at WARN and never returned. The database probe runs `SELECT 1`, the cache probe sets and reads a value, and the key-material probe checks the mounted key files of the access tokens. The handler calls the service directly, not through the query bus, so a health check does not depend on bus registration.

### The message broker is not part of readiness

No request writes to Kafka: a command writes its events to `outbox_messages` in the transaction of its change, and `outbox-relay` publishes them. An outage of the brokers therefore delays events and nothing else, so it must not take the API out of rotation. It stays visible through `user_service_outbox_publish_failures_total`, `user_service_outbox_pending`, `user_service_outbox_oldest_age_seconds` and the alerts over them.

Readiness also used to stop a deployment with wrong Kafka settings. The outbox relay does that now: it beats its heartbeat only after the brokers have answered a metadata request once, made with the settings it publishes with. A relay that never reaches them fails its startup probe, so the rolling update keeps the old pod and the release does not become healthy. The relay removes the heartbeat file of an earlier process when it starts, so a restarted container cannot pass on an old proof. After the first answer an outage does not stop the heartbeat. The price: a relay that starts during an outage is restarted until the brokers answer, and it could publish nothing in that time anyway. Because the container restart back-off grows with each restart, such a relay may take a few minutes to resume after the brokers are back.

## Consequences

Total latency is that of the slowest probe. Configuration validation requires the outer probe timeout to be at least the adapters' own limits, so a refused connection is reported with its real cause. Adding a probe means one adapter and one line in `Adapters::connect`. Readiness does not change during shutdown, because no draining flag ships. `/ping` passes through the same middleware as every route, so it carries the request id and the security headers and appears in the access log.

Alternatives rejected: a broker probe in readiness (an outage of Kafka would remove every web pod), a post-deploy gate that waits for an event to leave the outbox as the only check (the gate runs in the test environment only), liveness under `/api/health/live`, sequential probes, reporting only the first failure, a 503 for readiness and a `ListQueues` call (the broker is Kafka).
