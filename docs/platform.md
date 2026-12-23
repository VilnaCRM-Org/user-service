# The service on the VilnaCRM platform

What the k3s platform of `VilnaCRM-Org/bootstrap-infrastructure` accepts, how the chart in `deploy/helm/user-service/` meets it, and what must exist before the first serve in the test cluster (epic E14, issue 573). The comparison is with bootstrap-infrastructure at commit `caf8b9e9f6796e8dcf684f681eb6f73360b67bdc` and the library chart `vilna-service` 0.8.0.

## Contents

- [Stories of epic E14](#stories-of-epic-e14)
- [What the platform accepts and what the chart does](#what-the-platform-accepts-and-what-the-chart-does)
- [Prerequisites before the first serve](#prerequisites-before-the-first-serve)
- [Workflow callers](#workflow-callers)
- [Differences from the texts of the epic](#differences-from-the-texts-of-the-epic)
- [Order of the first deploy](#order-of-the-first-deploy)
- [Decisions for the owner](#decisions-for-the-owner)

## Stories of epic E14

"Rewrite" is the Rust rewrite (`specs/621-rust-rewrite/epics.md`, issue 621).

| Story | State | What is left |
| --- | --- | --- |
| S14.1 Production image | done by the rewrite | nothing |
| S14.2 Idempotent consumers | done by the rewrite | accepted deviation: the story asks for a static check that fails on a consumer without a claim. There is none, because the claim in `processed_messages` stands before every handler and a handler cannot skip it |
| S14.3 Kafka and `user.events.v1` | done by the rewrite; the private authority of the brokers (`KAFKA_SSL_CA_FILE`) was missing and is added here | nothing |
| S14.4 Metrics, health, JSON logs | done by the rewrite | nothing; a log line has a `trace_id` only when the request brings `traceparent` |
| S14.5 SMTP, no AWS | done by the rewrite | nothing |
| S14.6 Feature flags | done by the rewrite; `make flags-lint` now checks the file of each environment by itself | nothing |
| S14.7 Chart, routes, CORS, workflows | chart finished here; the workflow callers are written but not active | [Workflow callers](#workflow-callers) |
| S14.8 Workers and migrations | done by the rewrite; fitted to the platform here | nothing |
| S14.9 Test suites on PostgreSQL 19 | done by the rewrite | nothing |
| S14.10 Sealed application keys | wiring finished here: sealed Secrets, the check that a key file pair belongs together, and the stop on a changed key | the owner seals the keys |
| S14.11 Dump and import rehearsal | outdated (greenfield) | nothing |
| S14.12 Exposure ladder | still needed | needs a running cluster |
| S14.13 Dark promotion, budgets, egress | partly: the soak now fails above 80 % of the memory limits of production | nothing yet stops a promotion after a red soak; the soak does not use the smaller limits of test; the promotion and the egress tests need a running cluster |
| S14.14 Post-deploy gate | the gate Jobs now cover the password reset and allow no failed request | the commit status deploy/verify is work of the platform: its workflow does not exist yet |
| S14.15 Operability pack | done by the rewrite; alerts and runbooks for failed sign-ins and lockouts are added here | three alerts wait for metrics of the platform ([Observability](#observability)); an alert for the latency of the token endpoints: `make observability-lint` knows no histogram yet |
| S14.16 Valkey lost | done by the rewrite | nothing |
| S14.17 Redrive and dead letters | done by the rewrite; a test now proves that a redriven event is applied once | nothing |
| S14.18 Auth audit events | done by the rewrite | the 400-day archive is work of the platform; the password-reset lines have no source address |

## What the platform accepts and what the chart does

| Subject | Platform | Chart |
| --- | --- | --- |
| Library chart | a service builds on `vilna-service` from GHCR | the web Rollout is the one of the library; `vilna-service.digest` pins the archive, `make helm-test` downloads and compares it |
| Image | only `ghcr.io/vilnacrm-org/<service>` by digest | `vilna-service.image.digest`, set by Argo CD from `deploy/chart/release.yaml`; the zero digest of the values files only renders |
| Release record | `deploy/chart/release.yaml`, written by the release App only | the placeholder of a new service is committed |
| Names | release `user-service`, namespaces `user-service-test` and `user-service` | the same |
| Canary | Argo Rollouts; a Job that the Rollouts controller creates is refused | the canary is judged by Prometheus queries, not by a k6 Job. **This is weaker**: in test it proves that the new pods are ready, hold or are opening a database connection and reach Valkey, and calls no endpoint. The gate Jobs after the sync call them |
| Network policies | owned by the tenancy, chosen by the labels `vilna.io/egress-<class>` and `vilna.io/egress: external` | each role carries only the labels that it needs; the policies of the chart are off (`networkPolicy.enabled: false`) |
| Quota, size `small` | test: 500m CPU, 512Mi requested, 1Gi limit, 10 pods; prod: 1 CPU, 1Gi, 2Gi, 20 pods | the peak during a canary with one Job, in test 300m, 352Mi, 960Mi and 5 pods; in prod 525m, 768Mi, 1920Mi and 8 pods (`scripts/service/platform-chart-check.py`). The surge pod of a worker is not in these numbers: when it does not fit beside a canary, it waits for the canary to end |
| Priority | `vilna-test`; in prod `vilna-prod` and `vilna-batch` | the same |
| Metrics | scraped on ports 9090 and 9091 | ServiceMonitors for web and workers, no PodMonitor |
| Admission | the offline checker `platform_chart_admission.py` | no finding except `AD005` for the `SealedSecret` objects: the offline checker admits no such kind yet. The sealed values need it, so `platform-chart-check.py` accepts this one finding and no other |

`make helm-test` repeats the comparison: it renders both environments as Argo CD does and runs the admission checker of the pinned commit.

## Prerequisites before the first serve

Everything below is for the test cluster. Nothing of it exists today. The chart is written against these names; where the platform picks another one, change `values-test.yaml`.

### Tenant

| Item | Value |
| --- | --- |
| Tenant entry | `name: user-service`, `size: small`, `kafka: true`, `gateway: false`; the catalogue refuses `kafka: true` until the Kafka admission controls exist (S5.3, S6.5) |
| Ingress | from the API gateway to port 8080 |
| Scrape ports | 9090 and 9091 |
| Egress classes | `databases`, `kafka`, `valkey`, `flags`, `external` and a new class `mail` for the mail catcher |
| Deploy switch | `deploy.test: true` in the tenant entry, so that the ApplicationSet creates `user-service-test`; the platform refuses it (TN016) until its admission policies enforce |
| Sealed Secrets | `user-service-test` in `additionalNamespaces` of the add-on and its Role and RoleBinding in `platform/rbac/sealed-secrets.yaml`; without them no `SealedSecret` here is ever unsealed |
| Offline checker | `SealedSecret` as an admitted kind (`AD005` today) |
| Observability | the namespace in the watched namespaces, the targets and the RBAC of the observability add-on |
| Admission | the image `docker.io/schemathesis/schemathesis@sha256:ddf8b3c9e0b3ee7edfa65dad4d0c0e05c53fb5d92f99db379d40da01883474c7` in the list of service images (the k6 image is admitted already) |

### Database

| Item | Value |
| --- | --- |
| Cluster | CloudNativePG `pg` in the namespace `databases`, which has this name in both environments, PostgreSQL 19 |
| Database and login | `users`, owned by the login `users` |
| Pooler | `pg-pooler.databases.svc:5432` with `sslmode=require`: this address goes into the sealed `DATABASE_URL`. PgBouncer 1.21 or later in transaction mode, `max_prepared_statements` at least 100, and `track_extra_parameters` with `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`: without it the service runs **without these limits and gets no error**, because CloudNativePG lets the pooler ignore unknown `options` ([operations.md](operations.md#pooler-parameters)) |
| Direct service | `pg-rw.databases.svc:5432` with `sslmode=require`, for the migrate Job only |
| Secret | `pg-role-users` with `username` and `password`, in `user-service-test` before the first sync, because the migrate Job runs before the objects of this chart. The owner seals one password three times: for the login, for this Secret and inside `DATABASE_URL`. The databases add-on writes the Secret; it needs the namespace, and Sealed Secrets in it, first |
| Connections | at most 52 clients at the pooler, when every role is replaced at once: web 2 x 8, relays 2 x (3 + 10), consumer 2 x 4, reaper 2; one more on the direct service for the migrate Job. In test the pooler accepts 400 clients and opens at most 25 server connections for the login `users`; the login may have 30 |

The names and sizes are those of the databases add-on, [bootstrap-infrastructure pull request 905](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/905), which is not merged yet. Its library chart 0.8.1 changes only the network policies that a chart renders itself; this chart renders none on the platform, so it stays on 0.8.0.

### Kafka

| Item | Value |
| --- | --- |
| Listener | `kafka.kafka-test.svc:9093`, SASL_SSL |
| Login | SCRAM-SHA-512, user `user-service` |
| Authority | ConfigMap `kafka-ca` with the key `ca.crt`, copied into `user-service-test`: the replicator needs this namespace in `targets` and `kafka-test` in `pushAllowedSourceNamespaces` |
| Topics | the four of `deploy/kafka/topics.yaml`: `user.events.v1` and `user.events.v1.retry` (3 partitions, 14 days), `user.events.v1.dlq` (3 partitions, 30 days), `notifications` (1 partition, 7 days) |
| Rights | the table in [operations.md](operations.md#transport-security-kafka-acls-and-the-gateway-network), nothing more; the service creates no topic |

### Valkey

| Item | Value |
| --- | --- |
| Login | an ACL user of its own; the URL goes into the sealed `VALKEY_URL` |
| Keys | only `us:*` |
| Commands | `ping`, `get`, `set`, `getdel`, `del`, `pttl`, `exists`, `incr`, `pexpire`, `hmget`, `hset`, `eval`, `evalsha`, `script load`, `client setinfo`, `select` |
| Memory | about 100 MB |
| Eviction | must not evict keys that have a lifetime before they end, or a lockout ends early |
| TLS | optional in test; production refuses a `redis://` URL |

The user `user-service` of the service `valkey-acl` in `docker-compose.yml` has exactly these rights, and the integration tests run with it.

### Object storage, mail, flags and routes

| Item | Value |
| --- | --- |
| Object storage | the R2 bucket `user-service-avatars-test`, private, and a token that may read, write and delete objects in this bucket only |
| Mail catcher | `mailpit.mail-test.svc`, ports 1025 (SMTP) and 8025 (API), in a namespace of the class `mail`; the smoke test reads the confirmation and reset mails there |
| Mail relay | none in test; production uses `smtp-relay.brevo.com:587`, whose free plan sends 300 mails a day |
| Flag relay | `flags.flags-test.svc:1031`, which reads `deploy/flags/test.yaml` |
| Routes | the entries of `deploy/routes/user-service.json` in the gateway, with the upstream `http://user-service-web.user-service-test.svc:8080` and the origin `https://app.vilnacrmtest.com` in place of the two placeholders of the file |
| Hosts | `api.vilnacrmtest.com` to the gateway, `app.vilnacrmtest.com` to the frontend, with certificates |
| Smoke client | an OAuth client for the last gate Job; see step 7 of [Order of the first deploy](#order-of-the-first-deploy) |

### Observability

The platform exports one metric of kube-state-metrics only, `kube_pod_container_status_restarts_total`, and with the labels `exported_namespace` and `exported_pod`. Until it also exports the following ones, with the plain labels `namespace` and `pod`, these alerts never fire:

| Alert | Metrics |
| --- | --- |
| `UserServiceWebNotReady` | `kube_pod_owner`, `kube_pod_status_ready` |
| `UserServiceWorkerUnavailable` | `kube_deployment_status_replicas_available` |
| `UserServicePodRestarting` | `kube_pod_container_status_restarts_total` with the plain labels |

### Memory

The service needs 352Mi requested and 960Mi of limits at its peak; its share of Valkey is about 100 MB. The databases, Kafka and the mail catcher have budgets of their own.

## Workflow callers

The two callers of the workflows of bootstrap-infrastructure are written, pinned to v0.53.0 and checked with actionlint and zizmor. They are **not active**: they are in `deploy/platform-activation/`, because two checks of this repository refuse any job that calls a workflow with these properties. An agent may not weaken a check, so a maintainer decides.

| File | Refused by | Why | Change to decide |
| --- | --- | --- | --- |
| `service-ci.yml.txt`, `publish.yml.txt` | `make validate-invariants`, rule (a) | every job needs `timeout-minutes`, and GitHub refuses that key in a job that calls a workflow | let the rule pass a job with `uses:` that is pinned to a commit of this organisation (`scripts/check-invariants.sh`, protected) |
| `publish.yml.txt` | `make secret-isolation`, rule 5 | a job that reads a secret needs `environment:`, and GitHub refuses that key in such a job too; the called job enters the Environment `publish` itself | let the rule pass this one caller, by its full workflow path and commit, with the `main` condition kept |

`publish.yml.txt` starts with `scripts/service/platform-readiness.py`, which refuses to publish while `values-test.yaml` holds a placeholder. `release-image.yml` publishes on tags today; when `publish.yml` is active, one of the two should go. `release-image.yml` first waits until every required check of the commit is green; `publish.yml.txt`, like the caller of the website, does not. Keep that guard when the two become one.

## Differences from the texts of the epic

- The chart stays in `deploy/helm/user-service/`; the website has it in `deploy/chart/`. A protected file names the present path. Only `release.yaml` is in `deploy/chart/`. The test environment does not mind. The **promotion to production** does: it reads the chart files from `deploy/chart/`.
- `release-pr.yml`, `promote.yml` and the release baselines of bootstrap-infrastructure name the service `website`. They need a second service before a release of this one can be recorded or promoted.
- The release check of bootstrap-infrastructure lets the version bot change only `CHANGELOG.md` and the version in `package.json`. The bot of this repository changes `CHANGELOG.md`, `Cargo.toml` and `Cargo.lock`. Until the check accepts a change of the version lines there, **the first version commit after the baseline blocks every later release**.
- The sealed values are in the values files, not in a folder of their own as in website, because the chart checks there that none is missing or in plain text.
- The outbox relay and the mail relay share one Deployment with two containers, as the rewrite decided. The consumer has its own.
- The canary is judged by metrics, because the admission policy refuses a k6 Job of the Rollouts controller. The k6 and Schemathesis Jobs run after the sync.
- The image is built for arm64 under emulation by the org workflow. A full Rust build may come near its limit of 60 minutes; this was not measured.

## Order of the first deploy

1. The platform provides the prerequisites above.
2. The owner seals the values and replaces `<account>` ([secrets.md](secrets.md#sealing-a-value)). `python3 scripts/service/platform-readiness.py --env test` must pass.
3. A maintainer decides about the two rules and activates the callers.
4. The owner creates the Environment `publish` (only `main`) with `COSIGN_PRIVATE_KEY` and `COSIGN_PASSWORD`, and sets the variable `USER_SERVICE_PUBLISH_ENABLED` to `true`.
5. The first merge to `main` publishes a digest. The release App records it in `deploy/chart/release.yaml`, and Argo CD deploys it.
6. The migrate Job runs, the pods start and the gate Jobs run. The first start records the fingerprints of the keys. The Jobs `smoke` and `schemathesis` pass; `k6-smoke` **fails this once**, because its OAuth client cannot exist before the tables do.
7. A maintainer creates that client in the database of test and syncs again. The identifier has at most 32 characters (a UUID with dashes is too long). The identifier and the secret are the two values sealed under `sealedSecrets.smokeClient`; the table takes the SHA-256 of the secret in lower-case hexadecimal, never the secret:

   ```sql
   INSERT INTO oauth2_clients (identifier, name, secret, redirect_uris, grants, scopes, active, allow_plain_text_pkce)
   VALUES ('<client-id>', 'Smoke test', '<sha256-of-client-secret>', '[]', '["client_credentials"]', '["email"]', TRUE, FALSE);
   ```

## Decisions for the owner

1. Do the two rules above get their narrow exception, or does the platform offer another way to publish?
2. Is the free plan of the mail relay (300 mails a day) enough for production?
3. Does the chart move to `deploy/chart/`, or does the promotion of bootstrap-infrastructure learn the path of a chart?
