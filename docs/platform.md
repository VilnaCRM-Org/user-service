# The service on the VilnaCRM platform

What the k3s platform of `VilnaCRM-Org/bootstrap-infrastructure` accepts, how the chart in `deploy/chart/` meets it, and what must exist before the first serve in the test cluster (epic E14, issue 573). The comparison was last made on 2026-12-27 with bootstrap-infrastructure at v0.84.0 (commit `537ec850e54998a12e8a98cfef8a37f98b21268d`) and the library chart `vilna-service` 0.12.0; the chart pins 0.15.0 since 2026-12-29, for the [check through the gateway](#the-check-through-the-gateway). That commit holds the pull requests [902](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/902) (Kafka, Valkey), [904](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/904) (flags), [905](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/905) (databases), [910](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/910) (tenants of the services) and [926](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/926) (suites after a deploy). Kafka, Valkey, the databases, the flags, Sealed Secrets and the mail catcher are switched off in test and prod.

## Contents

- [Stories of epic E14](#stories-of-epic-e14)
- [What the platform accepts and what the chart does](#what-the-platform-accepts-and-what-the-chart-does)
- [Prerequisites before the first serve](#prerequisites-before-the-first-serve)
- [What the platform still has to add](#what-the-platform-still-has-to-add)
- [Prepared files](#prepared-files)
- [Switching on Kafka](#switching-on-kafka)
- [Workflow callers](#workflow-callers)
- [Differences from the texts of the epic](#differences-from-the-texts-of-the-epic)
- [Order of the first deploy](#order-of-the-first-deploy)
- [Decisions for the owner](#decisions-for-the-owner)

## Stories of epic E14

"Rewrite" is the Rust rewrite (`specs/621-rust-rewrite/epics.md`, issue 621). S21.5 belongs to another epic, but its code is here.

| Story | State | What is left |
| --- | --- | --- |
| S14.1 Production image | done by the rewrite | nothing |
| S14.2 Idempotent consumers | done by the rewrite | accepted deviation: the story asks for a static check that fails on a consumer without a claim. There is none, because the claim in `processed_messages` stands before every handler and a handler cannot skip it |
| S14.3 Kafka and `user.events.v1` | done by the rewrite; the private authority of the brokers (`KAFKA_SSL_CA_FILE`) was missing and is added here | nothing |
| S14.4 Metrics, health, JSON logs | done by the rewrite | nothing; a log line has a `trace_id` only when the request brings `traceparent` |
| S14.5 SMTP, no AWS | done by the rewrite | nothing |
| S14.6 Feature flags | done by the rewrite; `make flags-lint` now checks the file of each environment by itself | nothing |
| S14.7 Chart, routes, CORS, workflows | done here; publishing waits for the owner to switch it on | [Workflow callers](#workflow-callers) |
| S14.8 Workers and migrations | done by the rewrite; fitted to the platform here | nothing |
| S14.9 Test suites on PostgreSQL 19 | done by the rewrite | nothing |
| S14.10 Sealed application keys | done: sealed Secrets, the check that a key file pair belongs together, the stop on a changed key, and a test that a second instance accepts the token of the first only with the same keys | the owner seals the keys |
| S14.11 Dump and import rehearsal | outdated (greenfield) | nothing |
| S14.12 Exposure ladder | runbook written: [exposure-ladder.md](exposure-ladder.md) | the rehearsal needs a running cluster and a caller that reads the flag |
| S14.13 Dark promotion, budgets, egress | done as far as code can: the soak runs weekly and fails above 80 % of the smaller memory limit of test and production; `publish.yml` publishes nothing without a green soak of the last 14 days and green checks of the commit. **Open:** an unsigned availability record stops a flag step above 5 %, but not a dark promotion to production (item 15 of [the list](#what-the-platform-still-has-to-add)) | the promotion, and the egress proof of the gate Jobs ([Egress](#egress)), need a running cluster |
| S14.14 Post-deploy gate | done as far as code can: the gate Jobs in the cluster, `make test-deployed-smoke` and `make test-deployed-schemathesis` against the public address, `GET /version.json`, and the caller as a [prepared file](#prepared-files) | the owner applies the prepared change of a protected file; the first deploy does not need it |
| S14.15 Operability pack | done: alerts and runbooks for failed sign-ins, lockouts and slow token endpoints | three alerts wait for metrics of the platform ([Observability](#observability)) |
| S14.16 Valkey lost | done by the rewrite | nothing |
| S14.17 Redrive and dead letters | done by the rewrite; a test now proves that a redriven event is applied once | nothing |
| S14.18 Auth audit events | done by the rewrite; every line names the address of the caller when the service knows it | the log collector knows an audit line by the field `audit_event`, while the lines have `event`. So the log store keeps them as ordinary masked lines, in which the names of the token, session, password-reset and passkey events are cut, and none goes to the 400-day archive, which is off. Under either name the store keeps only the network of the address, no `session_id` and no hash of an account (item 18 of [the list](#what-the-platform-still-has-to-add)) |
| S21.5 Prepared statements behind PgBouncer | done for sqlx: `make integration-tests-pooler` runs the integration suite with PgBouncer in transaction mode; only the tests that need a session (`migrate`, a pool without a statement cache) connect directly. It proves named statements over several server connections, after the loss of a server connection and in a burst of 32 clients, and that the login opens no other database through the pooler | the same check against the real pooler of the platform |

## What the platform accepts and what the chart does

| Subject | Platform | Chart |
| --- | --- | --- |
| Library chart | a service builds on `vilna-service` from GHCR | the web Rollout is the one of the library; `vilna-service.digest` pins the archive, `make helm-test` downloads and compares it |
| Image | only `ghcr.io/vilnacrm-org/<service>` by digest | `vilna-service.image.digest`, set by Argo CD from `deploy/chart/release.yaml`; the zero digest of the values files only renders |
| Release record | `deploy/chart/release.yaml`, written by the release App only | the placeholder of a new service is committed |
| Names | release `user-service`, namespaces `user-service-test` and `user-service` | the same |
| Canary | Argo Rollouts; a Job that the Rollouts controller creates is refused | the canary is judged by Prometheus queries, not by a k6 Job. **This is weaker**: in test it proves that the new pods are ready, hold or are opening a database connection and reach Valkey, and calls no endpoint. The gate Jobs after the sync call them |
| Network policies | owned by the tenancy, chosen by the labels `vilna.io/egress-<class>` and `vilna.io/egress: external` | each role carries only the labels that it needs; the policies of the chart are off (`networkPolicy.enabled: false`) |
| Quota, size `small` | test: 500m CPU, 512Mi requested, 1Gi limit, 10 pods; prod: 1 CPU, 1Gi, 2Gi, 20 pods | the peak during a canary with one Job, in test 300m, 352Mi, 1024Mi (all of the limit quota) and 5 pods; in prod 525m, 768Mi, 1920Mi and 8 pods (`scripts/service/platform-chart-check.py`). Finished Jobs count too: test allows 10 Jobs and needs 20 (item 20 of [the list](#what-the-platform-still-has-to-add)). The surge pod of a worker is not in these numbers: when it does not fit beside a canary, it waits for the canary to end |
| Priority | `vilna-test`; in prod `vilna-prod` and `vilna-batch` | the same |
| Commit of the running release | `https://<host>/version.json` with `Cache-Control: no-store` | `GET /version.json` answers `{"commit":"<40 hexadecimal digits>"}`, without a token and without any dependency; the image build sets it (`COMMIT_SHA`) |
| Metrics | scraped on ports 9090 and 9091; a scrape must not follow a redirect | ServiceMonitors for web and workers with `followRedirects: false`, no PodMonitor |
| Admission | the offline checker `platform_chart_admission.py` | no finding; `platform-chart-check.py` fails on every one |

`make helm-test` repeats the comparison: it renders both environments as Argo CD does and runs the admission checker of the pinned commit.

## Prerequisites before the first serve

Everything below is for the test cluster. The code of the platform is on `main`, but nothing of it runs today unless a row says so. The chart is written against these names; where the platform picks another one, change `values-test.yaml`.

### Tenant

| Item | Value |
| --- | --- |
| Tenant entry | `name: user-service`, `size: small`, `gateway: false`. It is on `main` with `kafka: false`; the catalogue refuses `kafka: true` (TN001) until item 2 of [the list](#what-the-platform-still-has-to-add) is done |
| Ingress | from the API gateway to port 8080 |
| Scrape ports | 9090 and 9091 |
| Egress classes | `databases`, `kafka`, `valkey`, `flags`, `external` and `mail`: all are in the tenant entry |
| Deploy switch | `deploy.test: true` in the tenant entry, so that the ApplicationSet creates `user-service-test`; it is `false` today |
| Sealed Secrets | the add-on in test. Its rights in `user-service-test` are on `main` |
| Observability | the namespace in the watched namespaces, the targets and the RBAC of the observability add-on (item 8) |
| Admission | nothing: the images of the k6 and the Schemathesis Jobs and the CronJob `user-service-reap` are admitted |

### Database

| Item | Value |
| --- | --- |
| Cluster | CloudNativePG `pg` in the namespace `databases`, which has this name in both environments, PostgreSQL 19: 19.0 today, and later minor versions of 19 without a change here |
| Database and login | `users`, owned by the login `users` |
| Pooler | `pg-pooler.databases.svc:5432` with `sslmode=require`: this address goes into the sealed `DATABASE_URL`. PgBouncer 1.21 or later in transaction mode, `max_prepared_statements` 200 (at least 100), and `track_extra_parameters` with `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`: without it the service runs **without these limits and gets no error**, because CloudNativePG lets the pooler ignore unknown `options` ([operations.md](operations.md#pooler-parameters)) |
| Direct service | `pg-rw.databases.svc:5432` with `sslmode=require`, for the migrate Job only |
| Secret | `pg-role-users` with `username` and `password`, in `user-service-test` before the first sync, because the migrate Job runs before the objects of this chart. The owner seals one password three times: for the login, for this Secret and inside `DATABASE_URL`. The databases add-on writes the Secret; it needs the namespace, and Sealed Secrets in it, first |
| Connections | at most 52 clients at the pooler, when every role is replaced at once: web 2 x 8, relays 2 x (3 + 10), consumer 2 x 4, reaper 2; one more on the direct service for the migrate Job. In test the pooler accepts 400 clients and opens at most 25 server connections for the login `users`; the login may have 30 |

The names and sizes are those of the databases add-on, [bootstrap-infrastructure pull request 905](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/pull/905), which is on `main` and switched off.

### Kafka

| Item | Value |
| --- | --- |
| Listener | `kafka.kafka-test.svc:9093`, SASL_SSL |
| Login | SCRAM-SHA-512, user `user-service` |
| Authority | ConfigMap `kafka-ca` with the key `ca.crt`. The tenancy creates it for every tenant with the class `kafka`, once the certificate is in `authorities.kafka` of `platform/tenancy/values.yaml` (pull request 902) |
| Topics, user and rights | the declaration `vilna-service.kafka` in `deploy/chart/values.yaml`, switched on in the values of each environment ([Switching on Kafka](#switching-on-kafka)); the service creates no topic |

### Valkey

| Item | Value |
| --- | --- |
| Address in test | `valkey-0.valkey-test.svc.cluster.local:6379`, database 0, TLS only |
| Address in production | the Sentinels at `valkey-sentinel.valkey.svc.cluster.local:26379`, master `valkey`; the sealed `VALKEY_URL` then starts with `rediss+sentinel://` |
| Authority | ConfigMap `valkey-ca` with the key `ca.crt`, in the same way from `authorities.valkey`. The certificate of Valkey comes from a private authority, and without this ConfigMap no pod starts |
| Login | the ACL user `user-service`; the URL goes into the sealed `VALKEY_URL` |
| Keys | only `us:*` |
| Commands | `ping`, `get`, `set`, `getdel`, `del`, `pttl`, `exists`, `incr`, `pexpire`, `hmget`, `hset`, `eval`, `evalsha`, `script load`, `client setinfo`, `select` |
| Memory | about 100 MB. Pull request 902 gives the whole instance `maxmemory: 100mb`, so nothing is left for a second service |
| Eviction | must not evict keys that have a lifetime before they end, or a lockout ends early |

The user `user-service` of the service `valkey-acl` in `docker-compose.yml` has exactly these rights, and the integration tests run with it.

### Object storage, mail, flags and routes

| Item | Value |
| --- | --- |
| Object storage | the R2 bucket `user-service-avatars-test` with a public host for reading (a custom domain in Cloudflare; the API only links to it, as `https://<avatar-host>/avatars/<key>`), and a token that may read, write and delete objects in this bucket only |
| Mail catcher | `mailpit.mail-test.svc`, ports 1025 (SMTP) and 8025 (API), in a namespace of the class `mail`; the smoke test reads the confirmation and reset mails there |
| Mail relay | none in test; production uses `smtp-relay.brevo.com:587`, whose free plan sends 300 mails a day |
| Flag relay | `flags.flags.svc:1031` in both environments, which reads `deploy/flags/test.yaml` once items 9 and 10 of [the list](#what-the-platform-still-has-to-add) are done. The service itself evaluates no flag today: the callers do ([exposure-ladder.md](exposure-ladder.md)) |
| Routes | the entries of `deploy/routes/user-service.json` and an anonymous `GET /version.json`, which each release registers itself: [Routes in the gateway](#routes-in-the-gateway) |
| Hosts | `api.vilnacrmtest.com` to the gateway, `app.vilnacrmtest.com` to the frontend, with certificates |
| Smoke client | nothing. The Job `gate-client` registers the OAuth client of the last gate Job in the database, with the credentials sealed under `sealedSecrets.smokeClient` |

### Routes in the gateway

A release registers its routes itself. The last step of the canary runs the client of api-gateway-service (its command `route-register`) in one Job, when every check has passed and only the new version serves. So a canary that a check aborts changes no route. If the Job fails, the release is aborted too, but the gateway can have the new routes by then: see [When the registration fails](#when-the-registration-fails). A rollback to an older version that had been replaced is a release, whose last step registers the older routes. A change of the routes alone also starts a canary, through the annotation `checksum/routes`.

| Part | Where |
| --- | --- |
| The routes | `deploy/routes/user-service.json`, the generated file that `make routes-drift` checks, copied to `deploy/chart/files/routes.json` by `scripts/service/check-gate-lanes.py --sync`; `make check-gate-lanes` compares the two |
| What the chart adds | the host of `apiBaseUrl`, the upstream `user-service`, the origin `frontendBaseUrl`, and an anonymous `GET /version.json`, which is no operation of the API (`deploy/chart/templates/_routes.tpl`) |
| The website | `gatewayRoutes.graphqlOrigins` may call `POST /api/graphql` and nothing else. This route allows no credentials, so a page of the website cannot use a cookie of the CRM |
| Open without a role | `POST /api/signout`, and `POST` and `DELETE /api/users/{id}/avatar` (decision of the owner, 2026-12-29). The gateway checks no token there. The service refuses a call without a token, with a session that has ended and, for the picture, for another user (`crates/service/tests/integration/gateway_open_routes.rs`) |
| The client | `vilna-service.routeRegister`: the image of api-gateway-service by its digest, its command, and the address of the gateway of the same environment |
| Who may register what | the gateway admits the ServiceAccount `user-service` for its reviewed hosts, paths, anonymous routes and origins, and answers 403 to anything else |

`scripts/service/gateway-check.py` checks the whole way with real requests, as a browser sends them: register on the website, confirm, sign in, read the own account and sign out in the CRM, and the calls that the gateway or the service must refuse. It needs the address of the gateway and of a mail catcher, so it fits a disposable cluster and the test environment, never production.

A change of the digest or of an origin has an order: first the list of the platform (`images.routes`) or of the gateway (`serviceAccounts`), then the release of this service. In the other order the Job is refused, and the release is aborted.

#### When the registration fails

The release is aborted and the old version serves again. This also happens when a release reaches production before the gateway there has the reviewed list for it: wait until the gateway is live, then start the release again (step 3). Every release needs the gateway for this step, a hotfix too: while the management API of the gateway is down, no release of user-service gets through.

The routes can be stored although the Job failed. The client stores them first and then waits until every pod of the gateway confirms them, and it ends with `the gateway did not confirm that it serves them` when one does not. The limit of 300 seconds for the Job can also end a second try after the first one stored them. The old version then runs with the new routes: a new route gets 404 from the service, and a route that the release removed is closed.

1. Read the log of the Job in the namespace of the service: `kubectl -n <namespace> logs -l app.kubernetes.io/component=route-register --tail=20`. The Jobs are deleted after an hour.
2. An administrator of the gateway asks its management API: `GET /api/policy-status` shows whether every pod of the gateway has the newest version (`appliedVersion` equals `committedVersion`), and `GET /api/route-configurations/<host>` shows the stored routes.
3. Remove the cause and release again. The same version starts its canary again with `Retry` in Argo Rollouts. Going back to the version that still serves starts no canary and registers nothing, so the new routes stay. To put the older ones back at once, register them by hand.

| The log says | Cause |
| --- | --- |
| `gave up after` | the management API did not answer or answered 5xx for 200 seconds |
| `was refused with 403` | the reviewed list of the gateway does not name a host, path, open route or origin. Or an administrator attached a rate policy to a route of this service: the route file cannot name one yet, and the gateway does not let the service take it off, so every later registration fails until the administrator removes the policy |
| `did not confirm` | the routes are stored, and a pod of the gateway is behind |

**Register by hand.** `Retry` of the Rollout is the way for the routes of the new version, because only the pod of the Job can prove who it is: the gateway refuses a token of the ServiceAccount that `kubectl create token` made for no pod. For the routes of an older version, render its chart from its tag, which gives the ConfigMap `user-service-routes`. An administrator of the gateway writes the routes of its `routes.json` with `PUT /api/route-configurations/<host>`, with the identifier of the upstream as `upstreamId` in place of `upstream`. The call replaces the whole set of the host, so the routes of other services on that host go into it too.

**In an emergency** set `vilna-service.routeRegister.enabled: false` in the values file of the environment, in the same pull request as the hotfix. The release then has no such step, and the routes stay as they are. Switch it on again when the gateway is back; that starts a canary, which registers the routes.

**Back to a version without this step.** Such a version registers nothing, so the routes stay in the gateway and point to the running service. When the gateway goes back too, keep this order: first release the older user-service, then an administrator deletes the routes of user-service, then the gateway goes back. In the other order the older list of the gateway refuses the registration, and every release of user-service is aborted.

### The check through the gateway

In test only, a PostSync Job (`vilna-service.gatewayCheck`, library chart 0.15.0) signs up, signs in and asks for accounts through the API gateway after the gate lanes. A failed Job fails the sync, so the release cannot go to prod. The steps, the accounts that can stay behind and the way to switch it off are in [gateway-check.md](https://github.com/VilnaCRM-Org/bootstrap-infrastructure/blob/main/docs/gateway-check.md) of the platform. `values-prod.yaml` does not set it, and the library refuses it outside a `-test` namespace. The tenancy of the platform must list the egress classes `gateway-check` and `mail` for the service before the first release with it.

### Observability

The alerts below need metrics of kube-state-metrics with the plain labels `namespace` and `pod`. The platform copies all of them for each namespace that `workloads` names (item 8 of [the list](#what-the-platform-still-has-to-add)). Until then these alerts never fire:

| Alert | Metrics |
| --- | --- |
| `UserServiceWebNotReady` | `kube_pod_owner`, `kube_pod_status_ready` |
| `UserServiceWorkerUnavailable` | `kube_deployment_status_replicas_available` |
| `UserServicePodRestarting` | `kube_pod_container_status_restarts_total` with the plain labels |

`UserServiceDeadLettersDropped` fires without them, but reads `kube_pod_start_time` and `kube_pod_container_status_restarts_total` to see a drop made before the first scrape of a new pod or container.

### Memory

The service needs 352Mi requested and 1024Mi of limits at its peak, which is the whole limit quota of the size `small`: any higher limit in test needs a larger tenant size; its share of Valkey is about 100 MB. The databases, Kafka and the mail catcher have budgets of their own.

### Egress

Each class of the network policies is proven by a request that cannot succeed without it. The proofs run after a deploy to test; nothing of this ran on a cluster yet.

| Class | Proof |
| --- | --- |
| `databases`, `valkey` | the readiness check `GET /api/health` answers 204 only when the database answers, and the canary check `canary-valkey-failures` passes only when Valkey does; the gate Job `smoke` calls it first |
| `kafka` | at its start only: the outbox relay of `worker-outbox` passes its startup probe once the brokers have answered it. A change that restarts no relay pod, such as one of the network policy alone, is not proven by this. Readiness of the web pods does not ask Kafka ([operations](operations.md), "Kafka is not part of readiness") |
| `mail` | the gate Job `smoke` waits for the confirmation mail, which the mail relay hands to the catcher |
| `external` | none while `AVATAR_STORAGE_DRIVER` is `local` in test: the picture stays in the pod. With `s3`, the gate Job `smoke` uploads a picture to the object storage and deletes it |
| `flags` | none: the service sends no request to the relay today. The class is allowed for the day it reads its first flag |
| `gateway-check` (test only) | the [check through the gateway](#the-check-through-the-gateway) fails at its first step without it; it also uses `mail` |

## What the platform still has to add

This is the whole list, measured against v0.84.0. What is there already is not repeated, and the number of a finished item is not used again.

| # | Open item | Where | Needed for |
| --- | --- | --- | --- |
| 1 | Switch on in test, first Sealed Secrets, cert-manager, the replicator, `argo-rollouts-user-service` and `mail-test`, and then, with the sealed passwords, `databases`, `kafka`, `valkey` and `flags` | bootstrap-infrastructure, the order in its document `backend-launch.md` | the first serve |
| 2 | Let Sealed Secrets work in `databases`, `kafka-test` and `valkey-test`: all three are missing in its `additionalNamespaces` for test and in its Roles, and the policy `vilna-kafka-tenant` refuses its Role. Then lift TN001. The second Application `user-service-test-kafka`, which installs `deploy/chart` into `kafka-test` with the release name `user-service`, appears by itself in step 14 of [the order](#order-of-the-first-deploy) | bootstrap-infrastructure | topics and rights |
| 3 | The certificate of the Kafka authority in `authorities.kafka` of `platform/tenancy/values.yaml`, after cert-manager has issued it | tenancy; empty today | the start of a pod: without it `kafka-ca` does not exist, and the pods wait for their volume |
| 4 | The certificate of the Valkey authority in `authorities.valkey` of the same file | tenancy; empty today | the start of a pod, as in item 3 |
| 5 | `kafka: true` and `deploy.test: true` in the tenant entry, with the two AppProjects that `platform_tenancy.py projects --write` then adds | tenancy | the first serve |
| 6 | The first reviewed commit in `BASELINES` and the merger in `MERGERS` (file `_release_origin.py`): `510746938ad5` and `@Kravalg` alone. Every later commit of `main` must then be a squash merge that `@Kravalg` makes by hand, without auto-merge | release scripts; written in pull request 979, not on `main` | a release record |
| 7 | `user-service` in `SITES` (file `_site_probe.py`), with `api.vilnacrmtest.com` and `api.vilnacrm.com` | the probe scripts | the suites after a deploy, the promotion |
| 8 | The metrics of the service: `user-service-test` in `workloads`, `watch`, `victoria-metrics-operator.watchNamespaces` and `targets` (ports 9090 and 9091), and `argo-rollouts-user-service` in `metrics.clients` (and with port 8090 in `targets`, for the metrics of the controller itself). `clients` replaces the list of the base values, so it repeats the entries that are there | the add-on `observability`; the lines are ready in the values `backend.yaml` of its chart tests | the canary, whose analysis reads the metrics; the alerts |
| 9 | Access of a test namespace to the relay: `shared: true` in the class `flags`, in `platform/tenancy/values.yaml` and in `_networkpolicy.tpl` of the library chart, with a release of that chart | not on `main` yet; part of the switch-on of the flags | the callers of the flag |
| 10 | `deploy/flags/<env>.yaml` of this repository in `retriever.sources`, and a token for the relay that reads this repository too | the add-on `flags`; the token is made by the owner | the exposure ladder |
| 11 | The Job that registers the routes, in the list `images.routes` of the add-on `admission-policies`, with the digest and the command of `vilna-service.routeRegister`; and the website origins in the reviewed list of the gateway ([Routes in the gateway](#routes-in-the-gateway)) | bootstrap-infrastructure and api-gateway-service | the next release: without them its last canary step fails, and the release is aborted |
| 12 | A pass at Cloudflare for the runners of GitHub to the host `api`, which answered them with 403 on 2026-12-23 | the edge | the suites after a deploy |
| 13 | The commit status of the suites (`deploy` / `verify`): the permission "Commit statuses: write" of the release App, then the variable `DEPLOY_STATUS_ENABLED` | the owner | S14.14 |
| 14 | `user-service` in the variable `DEPLOYED_VERIFY_REQUIRED`, after a few green runs. Without it a red suite stops no promotion | the owner | S14.14, production |
| 15 | The release report in test, reachable for the promotion: the add-on `release-report` on (pull request 979), then `release-report` in both lists of `platform/addons/edge/values-test.yaml`. Merge that second change while no canary runs, because Traefik restarts. `promote.yml` and `service-rollback.yml` offer `user-service`, and the promotion refuses an unsigned [availability record](../deploy/flags/availability-record.yaml) | bootstrap-infrastructure | S14.13, production |
| 16 | More than 100 MB for Valkey before a second service uses it | the add-on `valkey` | the second service |
| 18 | The archive of the audit log for 400 days: no line of this service reaches it until it is on and both sides use the same names, because its collector asks for `audit_event` and `source_address` and the service writes `event` and `client_ip`. Also a decision on what the collector then still drops: `session_id`, the salted hash `account_ref`, and the address except its network (`/16` of IPv4, `/32` of IPv6) | `platform/addons/logs` of bootstrap-infrastructure, where `archive.enabled` is off (checked at v0.121.1, commit `64dc1d1e`) | S14.18 in production |
| 19 | The commit of v0.84.0 (`537ec850e54998a12e8a98cfef8a37f98b21268d`), which signs the images of this service, in `platform/signing/workflow-commits.txt` and in `workflowCommits` of `policy-controller`. Only the commit of an older version is there | bootstrap-infrastructure | before the signature policy is set to `enforce`; it is off today |
| 20 | `jobs: 20` for test in `sizes.small` of `platform/tenancy/values.yaml`. A finished Job counts, and a release has five hook Jobs, so with 10 the release after a failed one can be refused ([Names of the hook Jobs](operations.md#names-of-the-hook-jobs)) | tenancy; written for bootstrap-infrastructure#923, not on `main` | a release after a failed one |

The sealed values and the Environment `publish` are steps of the owner ([Order of the first deploy](#order-of-the-first-deploy)).

## Prepared files

The folder `deploy/platform-activation/` holds what cannot be active yet. `make platform-activation` (part of `make service-checks`) fails when a file no longer fits the repository.

| File | Waits for | How to switch it on |
| --- | --- | --- |
| `deployed-verify.patch` | the owner; the reusable workflow is on `main` of bootstrap-infrastructure | replace both `<COMMIT>` by one full commit of its `main`, `git apply` the patch and delete it. It changes the protected file `scripts/check-invariants.sh`, so the pull request needs the label `approved-config-change`. Last, set the variable `DEPLOYED_VERIFY_ENABLED` to `true` |

The suites after a deploy hold no secret, so they cover readiness, the refusals of the sign-in and token endpoints, and the `GET` operations. Registration, mail and sign-in with a real account stay in the gate Jobs in the cluster, where the mail catcher is reachable.

## Switching on Kafka

Argo CD installs the chart a second time in the namespace of Kafka. There it renders only the declaration of the topics, the user and the rights, the sealed password and the Job that applies them; `deploy/chart/tests/kafka_test.yaml` proves that no other template renders there. The declaration is `vilna-service.kafka` in `deploy/chart/values.yaml`. It is on in the values of both environments, and it takes effect only when the platform creates the second Application. Where it is off, an installation in the namespace of Kafka fails.

For each environment:

1. The platform runs Kafka in that environment (items 1 to 3 of [the list](#what-the-platform-still-has-to-add)).
2. The owner seals the password of the user `user-service` twice (`scripts/service/seal-values.py` does it): for the namespace of Kafka as the Secret `kafka-user-user-service`, and for the namespace of the service as `KAFKA_SASL_PASSWORD` ([secrets.md](secrets.md#sealing-a-value)). In the first one the key is `user-service`. The password has 24 to 128 letters and digits, for example from `openssl rand -hex 32`: the Job refuses any other character, so a base64 value fails.
3. Set `vilna-service.kafka.sealedUsers.platform.user-service` to the first one. `vilna-service.kafka.enabled` is `true` already: the library refuses the switch without a password, so a placeholder stands there until then.

`make platform-activation` fails when the declaration and the topics of the local broker (`deploy/kafka/topics.yaml`) differ, or when the values of an environment hold more of the declaration than these two keys.

## Workflow callers

Two workflows call the shared workflows of bootstrap-infrastructure, pinned to the commit of v0.84.0.

| File | What it does | When |
| --- | --- | --- |
| `.github/workflows/publish.yml` | builds the image, refuses a critical vulnerability, signs and pushes the image and the chart, then verifies the signature and starts the image | on a push to `main`, only when the variable `USER_SERVICE_PUBLISH_ENABLED` is `true`; it is not set today, so every job is skipped |
| `.github/workflows/service-ci.yml` | the check `release / Release shape`: only the release App may change `deploy/chart/release.yaml` | on every pull request, from the first one after this file is on `main` |

GitHub refuses `timeout-minutes` and `environment:` in a job that calls a workflow. The owner allowed one narrow exception for each rule: the workflow is on a list by file name, belongs to `VilnaCRM-Org/bootstrap-infrastructure` and is pinned by a full commit SHA, and the job has no steps. `make validate-invariants` lists `service-ci.yml` and `service-publish.yml` for the timeout; `make secret-isolation` lists only `service-publish.yml` for the Environment, wants every secret by name and keeps the condition on `main`. It also refuses every call, with or without a secret, that is neither in this repository nor on the list, and reads the parsed YAML for that. `tests/CLI/bats/called_workflows.bats` tests what stays refused.

A full SHA does not prove that a commit belongs to the organisation. Who approves a new pin checks that the commit is on `main` or a release tag of bootstrap-infrastructure.

`publish.yml` starts with `scripts/service/platform-readiness.py`, which refuses to publish while `values-test.yaml` holds a placeholder, has no sender for the mails, or names a user of the mail relay without a password. `publish.yml` then refuses without a green run of `soak.yml` on `main` that is at most 14 days old and covers every scenario (`scripts/service/soak-check.py`), and waits in two jobs, 80 minutes at most, until every required check of the commit is green (`scripts/service/release-ci-check.py`, as `release-image.yml` does). `release-image.yml` publishes on tags today; when `publish.yml` is switched on, one of the two should go.

## Differences from the texts of the epic

- The sealed values are in the values files, not in a folder of their own as in website, because the chart checks there that none is missing or in plain text.
- The outbox relay and the mail relay share one Deployment with two containers, as the rewrite decided. The consumer has its own.
- The canary is judged by metrics, because the admission policy refuses a k6 Job of the Rollouts controller. The k6 and Schemathesis Jobs run after the sync.
- The org workflow builds the images for amd64 and arm64 in one job of at most 60 minutes and emulates arm64. Measured on 2026-12-27 on 4 CPUs without publishing: the first of three compile steps took 1,333 s emulated and 84 s natively, so the whole build would take hours. So the compiler of the `Dockerfile` always runs on the platform of the builder and cross-compiles: both images together took 15 minutes.

## Order of the first deploy

### Steps of the owner for test

One line is one step, in this order. Every secret value is read from the standard input or made by a command that does not show it; [Seal all values of an environment](secrets.md#seal-all-values-of-an-environment) has the commands.

| # | Do | Must be seen |
| --- | --- | --- |
| 1 | Merge the first part of item 1 of [the list](#what-the-platform-still-has-to-add): Sealed Secrets, cert-manager, the replicator, the Rollouts controller and the mail catcher | they are Healthy in test, and the namespace `user-service-test` exists |
| 2 | May wait: create the R2 bucket `user-service-avatars-test` in Cloudflare, an R2 token with "Object Read & Write" for this bucket only, and connect `avatars.vilnacrmtest.com` to the bucket as its custom domain; leave the public `r2.dev` address off. Until then the pod keeps the pictures itself ([What a dark service may start without](#what-a-dark-service-may-start-without)) | the custom domain is active. Whoever knows the address of an avatar can see it; nobody can list the bucket. A removed avatar can stay visible for up to a day, because browsers and Cloudflare may keep it that long |
| 3 | `python3 scripts/service/seal-values.py --env test --cert sealed-secrets-test.pem` seals the values; three of the blobs are for the platform. It needs only the public certificate, so it can run before step 1. Press Enter at both questions while step 2 is not done. The passwords of this service for PostgreSQL, Valkey and Kafka come from here alone: leave `users` out of the command in step 4 of `databases.md` of bootstrap-infrastructure, and `user-service` out of the steps 4 and 5 under "Owner steps" of its `kafka.md`. A second password there would not fit, and the pods would not start | the command ends without an error; a failed value prints nothing |
| 4 | Merge items 2 to 4, and the rest of item 1 with these three blobs. | the databases, Kafka, Valkey and the flags are Healthy in test; `pg-role-users`, `kafka-ca` and `valkey-ca` are in `user-service-test` |
| 5 | Merge one pull request here: the blobs in `values-test.yaml` | `python3 scripts/service/platform-readiness.py --env test` passes |
| 6 | Set the [required checks](repository-settings.md#set-the-required-checks) of `main`, with `release / Release shape` as one more name, and a ruleset `main: history` without any exception that forbids to delete `main` and to force-push it. The check guards `deploy/chart/release.yaml`; it runs with `pull_request_target`, which this repository allows (green runs since 2026-12-27) | a new pull request lists the checks as required and all of them report |
| 7 | Create the Environment `publish` with `main` as its only branch, before its secrets: GitHub creates a missing Environment without protection | its settings name only `main` |
| 8 | `gh secret set COSIGN_PRIVATE_KEY --env publish -R VilnaCRM-Org/user-service < <key file>`, then `gh secret set COSIGN_PASSWORD --env publish -R VilnaCRM-Org/user-service`, which asks for the value | `gh secret list --env publish -R VilnaCRM-Org/user-service` lists both names |
| 9 | Have a green run of `soak.yml` on `main` that is at most 14 days old: `gh workflow run soak.yml -R VilnaCRM-Org/user-service` | `gh run list -R VilnaCRM-Org/user-service --workflow soak.yml --branch main` shows `success` |
| 10 | Review the whole repository, then `gh variable set USER_SERVICE_PUBLISH_ENABLED -R VilnaCRM-Org/user-service --body true` and merge one more pull request | `publish.yml` is green and names a digest |
| 11 | Without a break: install the App `vilna-release` on this repository, then create its five rulesets (`service-release.md`, "Rulesets for the App", with `user-service` in place of `website`) | as a person, `git push origin main:refs/heads/release/test` is refused |
| 12 | Only now make the packages `user-service` and `charts/user-service` public | `docker pull` of the digest works without a login |
| 13 | Name the commit of step 10 as the first reviewed commit (item 6) | a run of `Release PR` does not say `has no reviewed first commit` |
| 14 | Merge `kafka: true` and `deploy.test: true` for the tenant (item 5) and its metrics (item 8), then start the first release: `gh workflow run release-pr.yml -R VilnaCRM-Org/bootstrap-infrastructure -f service=user-service`, and merge the release pull request that it opens here | the Applications `user-service-test-kafka` and `user-service-test` appear together, because Argo CD makes both from the merged `release.yaml`. The first one is Synced and Healthy: its Job has made the topics, the user and the rights. Until it is done, the pod of `worker-outbox` may restart, because it is ready only after Kafka has accepted its login. Then the Jobs `migrate`, `gate-client`, `smoke`, `schemathesis` and `k6-smoke` pass, and the sync of the second one is `Succeeded`. Argo CD then deletes these Jobs; after a failure they stay ([Names of the hook Jobs](operations.md#names-of-the-hook-jobs)) |

The Job `gate-client` creates the client of `k6-smoke`: it runs `service register-oauth-client` with the values sealed under `sealedSecrets.smokeClient`, after the tables and the Secrets exist and before the first gate Job. It runs again at every sync, so a newly sealed secret needs no step in the database: it replaces the old one, because the client always has the same identifier. Its pod is the only one of the gate that reaches the database; production has no such Job.

The first start records the fingerprints of the keys, and a later start with other keys is refused ([Key change detection](secrets.md#key-change-detection)).

### What a dark service may start without

Without public traffic nobody uploads a picture and nobody registers. `check-config` accepts the values without these parts, and `platform-readiness.py` lets them pass once their placeholders are gone. Both environments start without the token of the avatar bucket: their values files hold no line for it.

| Left out | How it is added | What does not work until it is there |
| --- | --- | --- |
| Avatar bucket and its token, production | seal the token with `--asked-only` and add `AVATAR_S3_ACCESS_KEY_ID` and `AVATAR_S3_SECRET_ACCESS_KEY` to `sealedSecrets.secret.encryptedData`, always both | an upload ends with an error of the storage and stores nothing |
| Avatar bucket and its token, test | the same two keys, and `AVATAR_STORAGE_DRIVER: s3` in place of `local` (delete `AVATAR_STORAGE_PATH`) | the pod keeps a picture in its memory, so that the gate can upload and delete one. It is gone after a restart, and its link opens nothing. **The way to R2 is not tested in the cluster until then**; the suites of this repository test it against MinIO |
| Social sign-in, passkeys for production traffic | nothing to do, both are off | the sign-in with these methods |
| Public host | nothing to do | every request from outside; the suites after a deploy |

`seal-values.py --asked-only` seals the token later, and a new SMTP key of Brevo, without new keys. Without `SMTP_USERNAME` and `SMTP_PASSWORD` no mail is sent, so no registration and no password reset can be completed. Always set or remove both together: with the user name alone the service refuses to start in production. In test nothing else may be left out: the gate Jobs read mails, sign in as the smoke client and upload a picture.

### Steps of the owner for production

The waiting times are the decision of the owner; the checks stay. Until item 15 of [the list](#what-the-platform-still-has-to-add) is done, the promotion cannot see what test serves, so production waits for the platform. **It takes two releases**: only a release that follows one that the promotion has seen in test can be promoted.

| # | Do | Must be seen |
| --- | --- | --- |
| 1 | Merge the same switch-on changes of the platform for production, in the same order: first Sealed Secrets, then the add-ons that need three of the blobs of `python3 scripts/service/seal-values.py --env prod --cert sealed-secrets-prod.pem`. Press Enter at each question while steps 2 and 3 are not done, and keep the whole output for step 4. Never run it a second time without `--asked-only`: new passwords would not fit the add-ons. The passwords of this service come from here alone, as in test. The databases run PostgreSQL 19 there too, which the add-on refuses for the release 19.0 until `cluster.allowFirstRelease` is `true` | the add-ons are Healthy in production |
| 2 | Create the Brevo account, verify the domain `vilnacrm.com` and make an SMTP key (`mail-relay.md` of bootstrap-infrastructure) | SPF, DKIM and DMARC pass for a mail from `noreply@vilnacrm.com` |
| 3 | Create the R2 bucket `user-service-avatars` with a token and a custom domain of its own, as in step 2 for test | the custom domain is active, and `r2.dev` is off |
| 4 | Have one pull request prepared, and **do not merge it yet**. It also adds `.github/CODEOWNERS`, which makes you the required reviewer of `deploy/flags/availability-record.yaml` through the code owner rule of `main`; check that the rule is on, because the file alone only asks for a review and requires none: `gh api repos/VilnaCRM-Org/user-service/rules/branches/main` must show `"require_code_owner_review":true`. GitHub reads that file from `main`, so it protects every later change, not this one: make the commit with the signature yourself. A later change of the record must be opened by another account than yours, because GitHub does not count an approval of your own pull request. It holds the completed availability record, which carries your signature, and, if they are not on `main` yet, the blobs of step 1 (never those of test). With steps 2 and 3 done, add their values as [the table above](#what-a-dark-service-may-start-without) says, or start without them. The values may also come earlier, because nothing reads them before step 8 | `python3 scripts/service/platform-readiness.py --env prod` passes on its branch, and the diff of the pull request shows `signed: true` with your login and the date: the script does not read the record |
| 5 | Switch on the release report in test and create the label `hold-prod` here (both in `service-release.md`). Then let the promotion see the release that runs in test: `gh variable set USER_SERVICE_PROMOTION_AUTOMATION_ENABLED -R VilnaCRM-Org/bootstrap-infrastructure --body true`, then start **Promote** for `user-service` | the run says `test serves` this release. Only a release that follows such a one can be promoted |
| 6 | Now merge the pull request of step 4, then the release pull request that follows from it, and nothing else until this release is promoted. The record counts only when it is signed in the released commit itself and still on `main` | the canary of this release has ended well in test |
| 7 | Start **Promote** again after test has served it for 30 minutes | the branch of the production deploys exists in this repository and names this digest |
| 8 | Delete the variable of step 5, so that nobody watches production before the service runs there. Then merge for production the metrics of the service (item 8 of the list) while no canary runs in the cluster | the metrics add-on is Healthy |
| 9 | Only then set `deploy.prod: true` for the tenant; `kafka: true` is there since test. While the branch of step 7 is missing, this would stop the updates of every service | both Applications appear and are Healthy, first `user-service-kafka` with the topics, the user and the rights. Then set the variable again and start **Promote**, which watches the release and gives the verdict |

`publish.yml` checks the values of test only, because the image goes to test first. The same script checks production in step 4, with the same rules.

## Decisions for the owner

| Decision | Recommendation |
| --- | --- |
| Does a dark promotion to production need the signed availability record, as S14.13 says? | yes, and `promote.yml` checks it: the service then runs in production, also without traffic |
| Is the free plan of the mail relay (300 mails a day) enough for production? | yes for the start; take a paid plan before the exposure passes 5 %, because a registration, a reset and every changed address send a mail |
| Which workflow publishes: `publish.yml` or `release-image.yml`? | `publish.yml`; remove `release-image.yml` after its first green run |
| May a red or old soak stop a release for up to a day? | yes: a run takes hours, but memory above its budget ends in restarts of the pods. The way out is a new green run, not a switch |
| Who may reach `api.vilnacrmtest.com`? | only requests that pass the access rules of the test environment, with an exception for `/version.json` and the runners of the suites; without the exception the suites cannot run |
| Is the prepared change of `scripts/check-invariants.sh` accepted? It adds two workflows of the organisation to the list of callable ones, and one job that may write issues | yes; the first deploy does not need it |
